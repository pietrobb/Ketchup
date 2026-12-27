//! Boundary sampling and plane sections of generic extrusions.
use super::*;
use crate::contact::polygon::{self, Rings};
use crate::extent;
use ketchup_model::tolerance::{
    BOUNDARY_CHORD_MM, BOUNDARY_MIN_ANGLE_RAD, DEFAULT_LINEAR_TOLERANCE_MM,
};

fn distance2(a: [f64; 2], b: [f64; 2]) -> f64 {
    ketchup_geometry::linalg::distance(flat(a), flat(b))
}

/// Curved edges are sampled with a BOUNDARY_CHORD_MM mm chord tolerance. Straight edges
/// retain their exact vertices (including concave ones).
pub(crate) fn profile_outline(segments: &[ProgramProfileSegment]) -> Vec<[f64; 2]> {
    let mut points = Vec::new();
    for segment in segments {
        points.push(segment.start_mm);
        if let Some(arc) = segment.arc {
            let radius = distance2(segment.start_mm, arc.center_mm);
            let start = (segment.start_mm[1] - arc.center_mm[1])
                .atan2(segment.start_mm[0] - arc.center_mm[0]);
            let end =
                (segment.end_mm[1] - arc.center_mm[1]).atan2(segment.end_mm[0] - arc.center_mm[0]);
            let sign = if arc.clockwise { -1.0 } else { 1.0 };
            let span = ((end - start) * sign).rem_euclid(TAU);
            let span = if span < ketchup_model::tolerance::ROUNDING {
                TAU
            } else {
                span
            };
            let step = (2.0 * (1.0 - BOUNDARY_CHORD_MM / radius.max(BOUNDARY_CHORD_MM)).acos())
                .max(BOUNDARY_MIN_ANGLE_RAD);
            let count = (span / step).ceil() as usize;
            for i in 1..count {
                let angle = start + sign * span * i as f64 / count as f64;
                points.push([
                    arc.center_mm[0] + radius * angle.cos(),
                    arc.center_mm[1] + radius * angle.sin(),
                ]);
            }
        } else if segment.bezier.is_some() {
            let mut stack = vec![(0.0, 1.0, 0_u32)];
            while let Some((a, b, depth)) = stack.pop() {
                let p = segment.bezier_point(a);
                let q = segment.bezier_point(b);
                let deviation = [0.25, 0.5, 0.75]
                    .into_iter()
                    .map(|t| {
                        let actual = segment.bezier_point(a + (b - a) * t);
                        distance2(actual, [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t])
                    })
                    .fold(0.0, f64::max);
                if deviation > BOUNDARY_CHORD_MM && depth < 20 {
                    stack.push(((a + b) * 0.5, b, depth + 1));
                    stack.push((a, (a + b) * 0.5, depth + 1));
                } else if b < 1.0 {
                    points.push(q);
                }
            }
        }
    }
    points
}

/// How far beside a face its two sides are looked at: clear of the tolerance a
/// section takes its ends in with.
const BESIDE_MM: f64 = 10.0 * DEFAULT_LINEAR_TOLERANCE_MM;

/// `face` moved to its outer side, or to its inner one.
pub(super) fn beside(face: &FaceFrame, outer: bool) -> FaceFrame {
    let mut moved = face.clone();
    moved.offset(if outer { BESIDE_MM } else { -BESIDE_MM });
    moved
}

/// Section of `part`, as its first `operations` leave it, with the plane of
/// `face` (both in world), in the coordinates of `face`: its body and what
/// booleans, cuts and pockets take off or add. Holes and edge finishes are
/// left out. `None` where the solid is not followed: the plane meets a body
/// that is neither an extrusion nor turned all round square to the plane, or
/// a shell, or a face pushed after something was taken off.
pub(super) fn solid_section(
    part: &Part,
    operations: &[ProgramOperation],
    face: &FaceFrame,
) -> Option<Rings> {
    let (at, steps) = shaping(part, operations, face);
    let mut rings = body_section(part, operations, &at)?;
    for (index, operation, at) in steps {
        let (tool, kind) = match operation {
            ProgramOperation::Boolean(boolean) => {
                let tool = &boolean.tool;
                (solid_section(tool, &tool.operations, &at)?, boolean.kind)
            }
            ProgramOperation::Shell(_) if rings.is_empty() => continue,
            ProgramOperation::Shell(_) => return None,
            _ => (
                machined_section(part, index, operation, &at),
                ProgramBooleanKind::Subtract,
            ),
        };
        shape(&mut rings, &tool, kind);
    }
    Some(rings)
}

/// At least [`solid_section`]: what is not followed counts as its whole box
/// where it adds or keeps material, and as nothing where it takes some off.
fn widest_section(part: &Part, face: &FaceFrame) -> Rings {
    let (at, steps) = shaping(part, &part.operations, face);
    let mut rings = widest_body(part, &at);
    for (index, operation, at) in steps {
        let (tool, kind) = match operation {
            ProgramOperation::Boolean(boolean) => {
                let tool = &boolean.tool;
                let section = match boolean.kind {
                    ProgramBooleanKind::Subtract => {
                        let Some(section) = solid_section(tool, &tool.operations, &at) else {
                            continue;
                        };
                        section
                    }
                    _ => widest_section(tool, &at),
                };
                (section, boolean.kind)
            }
            _ => (
                machined_section(part, index, operation, &at),
                ProgramBooleanKind::Subtract,
            ),
        };
        shape(&mut rings, &tool, kind);
    }
    rings
}

fn has_area(rings: &Rings) -> bool {
    rings
        .iter()
        .any(|ring| polygon::area(&vec![ring.clone()]) > ketchup_model::tolerance::ROUNDING)
}

/// Whether the finished `part` has material in the plane of `face` (in world),
/// which its box before booleans, cuts and pockets reaches; `None`: not known.
pub(super) fn is_left(part: &Part, face: &FaceFrame) -> Option<bool> {
    // What nothing takes anything off there reaches as far as its box. A shell
    // leaves walls wherever there was material.
    let (at, steps) = shaping(part, &part.operations, face);
    let mut reached = widest_body(part, &at);
    let taken = steps.into_iter().any(|(index, operation, at)| {
        let tool = match operation {
            ProgramOperation::Boolean(boolean) => {
                let tool = widest_section(&boolean.tool, &at);
                match boolean.kind {
                    ProgramBooleanKind::Union => {
                        shape(&mut reached, &tool, boolean.kind);
                        return false;
                    }
                    ProgramBooleanKind::Intersect => return true,
                    ProgramBooleanKind::Subtract => tool,
                }
            }
            _ => machined_section(part, index, operation, &at),
        };
        has_area(&tool) && has_area(&polygon::boolean(&reached, &tool, false))
    });
    if !taken {
        return Some(true);
    }
    match solid_section(part, &part.operations, face) {
        Some(rings) => Some(has_area(&rings)),
        None => (!has_area(&widest_section(part, face))).then_some(false),
    }
}

/// Whether the finished `part` has material within `reach` of the box of
/// `other`; `None`: not known.
pub(super) fn is_left_near(part: &Part, other: &Part, reach: f64) -> Option<bool> {
    let (min, max) = other.local_bounds();
    let mut within = part.clone();
    within
        .operations
        .push(ProgramOperation::Boolean(Box::new(ProgramBoolean {
            name: String::new(),
            kind: ProgramBooleanKind::Intersect,
            tool: Part {
                at_mm: other.to_world(min.map(|value| value - reach)),
                body: ProgramPartBody::cuboid(std::array::from_fn(|axis| {
                    max[axis] - min[axis] + 2.0 * reach
                })),
                operations: Vec::new(),
                ..other.clone()
            },
        })));
    // A tool flush with the part leaves a face with nothing under it.
    let mut known = ends_in_flat_faces(part);
    for face in within.face_frames() {
        if face.kind != FaceKind::Planar || !has_area(&face.planar_rings()) {
            continue;
        }
        let under = beside(&within.world_face(&face), false);
        match solid_section(&within, &within.operations, &under) {
            Some(rings) if has_area(&rings) => return Some(true),
            Some(_) => {}
            None => known = false,
        }
    }
    known.then_some(false)
}

/// Whether whatever booleans leave of `part` has a flat face known to
/// [`Part::face_frames`]: an extrusion ends in its caps or where a tool with
/// flat sides cut it.
fn ends_in_flat_faces(part: &Part) -> bool {
    fn flat_sided(tool: &Part) -> bool {
        let straight = matches!(&tool.body, ProgramPartBody::Extrusion { segments, .. }
            if segments.iter().all(ProgramProfileSegment::is_line));
        straight && tool.booleans().all(|boolean| flat_sided(&boolean.tool))
    }
    matches!(part.body, ProgramPartBody::Extrusion { .. })
        && part.booleans().all(|boolean| flat_sided(&boolean.tool))
}

/// [`body_section`], or that of the body's box where it is not followed.
fn widest_body(part: &Part, at: &FaceFrame) -> Rings {
    body_section(part, &part.operations, at)
        .unwrap_or_else(|| extrusion_section(&part.body_box(), at))
}

/// The operations that take material off or add some, each with its index and
/// the plane of `face` as it was then, and the plane as it was at the body:
/// mirrors carry it back. Its face coordinates stay.
fn shaping<'a>(
    part: &Part,
    operations: &'a [ProgramOperation],
    face: &FaceFrame,
) -> (FaceFrame, Vec<(usize, &'a ProgramOperation, FaceFrame)>) {
    let mut at = face.clone();
    let mut steps = Vec::new();
    for (index, operation) in operations.iter().enumerate().rev() {
        match operation {
            ProgramOperation::Mirror(mirror) => at = part.mirrored_plane(mirror, &at),
            ProgramOperation::Boolean(_)
            | ProgramOperation::Cut(_)
            | ProgramOperation::Pocket(_)
            | ProgramOperation::Shell(_) => steps.push((index, operation, at.clone())),
            ProgramOperation::Hole(_)
            | ProgramOperation::Finish(_)
            | ProgramOperation::FaceOffset(_) => {}
        }
    }
    steps.reverse();
    (at, steps)
}

/// Section of what a cut or a pocket takes off `part`; empty for a shell.
fn machined_section(
    part: &Part,
    index: usize,
    operation: &ProgramOperation,
    at: &FaceFrame,
) -> Rings {
    match operation {
        ProgramOperation::Cut(cut) => extrusion_section(&part.cut_tool(index, cut), at),
        ProgramOperation::Pocket(pocket) => extrusion_section(&part.pocket_tool(pocket).tool, at),
        _ => Vec::new(),
    }
}

fn shape(rings: &mut Rings, tool: &Rings, kind: ProgramBooleanKind) {
    match kind {
        ProgramBooleanKind::Subtract if tool.is_empty() || rings.is_empty() => {}
        ProgramBooleanKind::Subtract => *rings = polygon::boolean(rings, tool, true),
        ProgramBooleanKind::Intersect => *rings = polygon::boolean(rings, tool, false),
        ProgramBooleanKind::Union => {
            let added = polygon::boolean(tool, rings, true);
            rings.extend(added);
        }
    }
}

/// [`solid_section`] of the body alone, with the faces `operations` push.
fn body_section(part: &Part, operations: &[ProgramOperation], face: &FaceFrame) -> Option<Rings> {
    let pushed =
        |operation: &ProgramOperation| matches!(operation, ProgramOperation::FaceOffset(_));
    if let ProgramPartBody::Extrusion {
        segments,
        distance_mm,
        caps,
    } = &part.body
    {
        if !operations.iter().any(pushed) {
            return Some(extrusion_section(part, face));
        }
        let mut whole = true;
        for operation in operations {
            match operation {
                ProgramOperation::FaceOffset(offset)
                    if !whole || !extent::follows(part, &offset.face) =>
                {
                    return None;
                }
                ProgramOperation::Boolean(_)
                | ProgramOperation::Cut(_)
                | ProgramOperation::Pocket(_) => whole = false,
                _ => {}
            }
        }
        let mut pulled = part.clone();
        pulled.operations = operations.iter().filter(|o| pushed(o)).cloned().collect();
        let (profile, span, _) = pulled.pulled_profile(segments, *distance_mm, caps);
        pulled.at_mm = part.to_world([0.0, 0.0, span[0]]);
        pulled.body = ProgramPartBody::extrusion(profile, span[1] - span[0]);
        return Some(extrusion_section(&pulled, face));
    }
    let (min, max) = part.body_bounds();
    let side = |corner: [f64; 3]| dot(minus(corner, face.origin_mm), face.normal);
    let sides = Obb::new(part.at_mm, &part.rotation, min, max)
        .corners()
        .map(side);
    if sides.iter().all(|&s| s > DEFAULT_LINEAR_TOLERANCE_MM)
        || sides.iter().all(|&s| s < -DEFAULT_LINEAR_TOLERANCE_MM)
    {
        return Some(Vec::new());
    }
    turned_section(part, face)
}

/// The circles in which a plane square to its axis cuts a body turned all round.
fn turned_section(part: &Part, face: &FaceFrame) -> Option<Rings> {
    let ProgramPartBody::Revolve {
        segments,
        axis_start_mm,
        axis_end_mm,
        angle_degrees,
    } = &part.body
    else {
        return None;
    };
    let start = flat(*axis_start_mm);
    let axis = frame::normalized(minus(flat(*axis_end_mm), start))?;
    let normal = frame::apply_transposed(&part.rotation, face.normal);
    if *angle_degrees < 360.0 || dot(axis, normal).abs() < 1.0 - ketchup_model::tolerance::ROUNDING
    {
        return None;
    }
    let height = dot(minus(part.to_local(face.origin_mm), start), axis);
    let across = [-axis[1], axis[0], 0.0];
    let outline: Vec<_> = profile_outline(segments)
        .into_iter()
        .map(|point| minus(flat(point), start))
        .map(|from| [dot(from, across), dot(from, axis) - height])
        .collect();
    let centre = face.coordinates(part.to_world(plus(start, scaled(axis, height))));
    let outline = vec![outline];
    let circles = polygon::edges(&outline)
        .filter(|(p, q)| (p[1] > 0.0) != (q[1] > 0.0))
        .map(|(p, q)| (p[0] + (q[0] - p[0]) * p[1] / (p[1] - q[1])).abs())
        .filter(|radius| *radius > BOUNDARY_CHORD_MM)
        .map(|radius| {
            let half = |from: f64, to: f64| ProgramProfileSegment {
                arc: Some(ProgramArc {
                    center_mm: centre,
                    clockwise: false,
                }),
                ..ProgramProfileSegment::line(
                    "",
                    [centre[0] + from, centre[1]],
                    [centre[0] + to, centre[1]],
                )
            };
            profile_outline(&[half(radius, -radius), half(-radius, radius)])
        });
    Some(circles.collect())
}

/// Section of an extrusion in world coordinates projected onto `face`.
/// Handles arbitrary relative rotation, concavity, and parallel side cuts.
pub(super) fn extrusion_section(tool: &Part, face: &FaceFrame) -> Rings {
    let ProgramPartBody::Extrusion {
        segments,
        distance_mm,
        ..
    } = &tool.body
    else {
        return Vec::new();
    };
    let outline = profile_outline(segments);
    let normal = frame::apply(&frame::transposed(&tool.rotation), face.normal);
    let origin = tool.to_local(face.origin_mm);
    let offset = dot(normal, origin);
    let project = |p| face.coordinates(tool.to_world(p));
    if normal[2].abs() > ketchup_model::tolerance::ROUNDING {
        let height = |p: [f64; 2]| (offset - normal[0] * p[0] - normal[1] * p[1]) / normal[2];
        let projected: Rings = vec![
            outline
                .iter()
                .map(|&p| project([p[0], p[1], height(p)]))
                .collect(),
        ];
        let heights: Vec<_> = outline.iter().map(|&point| height(point)).collect();
        if heights.iter().all(|&z| z < -DEFAULT_LINEAR_TOLERANCE_MM)
            || heights
                .iter()
                .all(|&z| z > distance_mm + DEFAULT_LINEAR_TOLERANCE_MM)
        {
            return Vec::new();
        }
        if heights.iter().all(|&z| {
            z >= -DEFAULT_LINEAR_TOLERANCE_MM && z <= distance_mm + DEFAULT_LINEAR_TOLERANCE_MM
        }) {
            return projected;
        }
        // Clip a convex enclosing rectangle by the two cap half-planes, then
        // intersect it with the actual outline, not a convex replacement.
        let (lo, hi) = projected[0].iter().fold(
            ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
            |(lo, hi), p| {
                (
                    std::array::from_fn(|i| lo[i].min(p[i] - 1.0)),
                    std::array::from_fn(|i| hi[i].max(p[i] + 1.0)),
                )
            },
        );
        let mut clip = vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
        for upper in [false, true] {
            let value = |p| {
                let z = tool.to_local(face.point(p))[2];
                if upper { z - distance_mm } else { -z }
            };
            let mut next = Vec::new();
            for (p, q) in clip
                .iter()
                .copied()
                .zip(clip.iter().copied().cycle().skip(1))
                .take(clip.len())
            {
                let (a, b) = (value(p), value(q));
                if a <= DEFAULT_LINEAR_TOLERANCE_MM {
                    next.push(p);
                }
                if (a <= DEFAULT_LINEAR_TOLERANCE_MM) != (b <= DEFAULT_LINEAR_TOLERANCE_MM) {
                    let t = a / (a - b);
                    next.push([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]);
                }
            }
            clip = next;
        }
        if clip.len() < 3 {
            return Vec::new();
        }
        polygon::boolean(&projected, &vec![clip], false)
    } else {
        let direction = [-normal[1], normal[0]];
        let value =
            |p: [f64; 2]| ketchup_geometry::linalg::dot2([normal[0], normal[1]], p) - offset;
        let mut hits = Vec::new();
        for (&p, &q) in outline
            .iter()
            .zip(outline.iter().cycle().skip(1))
            .take(outline.len())
        {
            let (a, b) = (value(p), value(q));
            if a.abs() <= DEFAULT_LINEAR_TOLERANCE_MM {
                hits.push(p);
            }
            if a * b < 0.0 {
                let t = a / (a - b);
                hits.push([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]);
            }
        }
        hits.sort_by(|p, q| {
            ketchup_geometry::linalg::dot2(*p, direction)
                .total_cmp(&ketchup_geometry::linalg::dot2(*q, direction))
        });
        hits.dedup_by(|p, q| distance2(*p, *q) < DEFAULT_LINEAR_TOLERANCE_MM);
        let outline = vec![outline];
        hits.windows(2)
            .filter_map(|pair| {
                let (p, q) = (pair[0], pair[1]);
                let mid = [(p[0] + q[0]) * 0.5, (p[1] + q[1]) * 0.5];
                (polygon::contains(&outline, mid)
                    || polygon::on_boundary(&outline, mid, DEFAULT_LINEAR_TOLERANCE_MM))
                .then(|| {
                    vec![
                        project([p[0], p[1], 0.0]),
                        project([q[0], q[1], 0.0]),
                        project([q[0], q[1], *distance_mm]),
                        project([p[0], p[1], *distance_mm]),
                    ]
                })
            })
            .collect()
    }
}
