//! How much of a face a drawn shape covers. The rectangles around the two are no answer:
//! those of parts turned against the drawing reach over their neighbours, which were then
//! cut instead of the part the shape lies on.

use super::{Arc2, CURVE_CHORDS, covers, loop_bounds, loop_polygon, within_loop};
use ketchup_geometry::linalg::{cross, dot, sub, sub2};
use ketchup_model::document::{ProfileSegment, Transform};
use ketchup_model::exact_product::ExactBodyPackage;
use ketchup_model::tolerance::{APPROXIMATION, ROUNDING};

/// A drawn loop in its own plane, ready to be laid on the faces of parts.
pub(super) struct FlatShape {
    polygon: Vec<[f64; 2]>,
    low: [f64; 2],
    high: [f64; 2],
    /// A tessellated face lies in the drawing's plane within this distance.
    plane_mm: f64,
    /// At most this much lies between its arcs and curves and their chords in the polygon.
    chords_mm2: f64,
    /// And they go at most this far past those.
    past_chords_mm: f64,
}

impl FlatShape {
    /// `None` when the loop is no outline that can be cut.
    pub(super) fn new(segments: &[ProfileSegment], plane_mm: f64) -> Option<Self> {
        let (low, high) = loop_bounds(segments);
        let beside = || segments.iter().map(beside_chords);
        Some(Self {
            polygon: loop_polygon(segments)?,
            low,
            high,
            plane_mm,
            chords_mm2: beside().map(|(area, _)| area).sum(),
            past_chords_mm: beside().map(|(_, height)| height).fold(0.0, f64::max),
        })
    }

    /// The area this shape shares with the faces of the part `package` lying in its plane:
    /// those looking along the shape's normal and those looking against it. `to_shape`
    /// takes the part to the coordinates the shape is drawn in; it may scale the part.
    /// Faces the shape only touches count as nothing.
    pub(super) fn shared_with(&self, package: &ExactBodyPackage, to_shape: Transform) -> [f64; 2] {
        let local = |p: [f64; 3]| to_shape.transform_point(p);
        // A mirrored part turns its triangles inside out.
        let [x, y, z] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            .map(|axis| to_shape.transform_vector(axis));
        let turned = dot(cross(x, y), z) < 0.0;
        // Every face the triangles below give lies in the part's bounds, so a part whose
        // bounds miss the shape is done without walking its triangles.
        let [min, max] = package.bounds_mm();
        let corners = (0..8).map(|index| {
            let pick = |axis: usize| [min, max][index >> axis & 1][axis];
            local([pick(0), pick(1), pick(2)])
        });
        let mut shared = [0.0; 2];
        if self.misses(corners) {
            return shared;
        }
        let vertices = package.vertices();
        for triangle in package.triangles() {
            let [Some(a), Some(b), Some(c)] = triangle.vertex_indices.map(|index| {
                vertices
                    .get(index as usize)
                    .map(|vertex| vertex.position_mm)
            }) else {
                continue;
            };
            let corners = [a, b, c].map(local);
            if corners.iter().any(|p| p[2].abs() > self.plane_mm) || self.misses(corners) {
                continue;
            }
            let [a, b, c] = corners;
            let normal = cross(sub(b, a), sub(c, a));
            let length = dot(normal, normal).sqrt();
            if length < ROUNDING {
                continue;
            }
            let cosine = normal[2] / length;
            if cosine.abs() >= 1.0 - APPROXIMATION {
                shared[usize::from((cosine < 0.0) != turned)] +=
                    shared_area(&self.polygon, &corners.map(|p| [p[0], p[1]]));
            }
        }
        shared.map(|area| self.if_covered(area))
    }

    fn shared(&self, part: &PushedPart) -> [f64; 2] {
        match part {
            PushedPart::Solid(package, to_shape) => self.shared_with(package, *to_shape),
            PushedPart::Box { side, against, .. } => {
                let area = self.if_covered(shared_area(&self.polygon, side));
                if *against { [0.0, area] } else { [area, 0.0] }
            }
        }
    }

    /// `area`, or nothing when shapes that only touch share as much.
    fn if_covered(&self, area: f64) -> f64 {
        if covers(&self.polygon, area, self.plane_mm) {
            area
        } else {
            0.0
        }
    }

    /// Whether the box around `corners`, given in the shape's own axes, stays clear of it.
    fn misses(&self, corners: impl IntoIterator<Item = [f64; 3]>) -> bool {
        let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for corner in corners {
            for axis in 0..3 {
                low[axis] = low[axis].min(corner[axis]);
                high[axis] = high[axis].max(corner[axis]);
            }
        }
        low[2] > self.plane_mm
            || high[2] < -self.plane_mm
            || (0..2).any(|axis| low[axis] >= self.high[axis] || high[axis] <= self.low[axis])
    }
}

/// A part as a push meets it, in the coordinates the pushed area is drawn in.
pub(super) enum PushedPart<'a> {
    /// Its solid, and where that stands.
    Solid(&'a ExactBodyPackage, Transform),
    /// Until it has one the corners of its box, and the side of that in the plane of the area,
    /// which looks along the push or, as `against`, the other way.
    Box {
        corners: [[f64; 3]; 8],
        side: [[f64; 2]; 4],
        against: bool,
    },
}

/// The area a push moves: what is drawn inside its outer outline stays, and with that the
/// parts it alone lies on.
pub(super) struct FlatArea {
    outer: FlatShape,
    kept: Vec<FlatShape>,
}

impl FlatArea {
    pub(super) fn new(outer: FlatShape, kept: Vec<FlatShape>) -> Self {
        Self { outer, kept }
    }

    /// The area it shares with `part`, as [`FlatShape::shared_with`] gives it.
    pub(super) fn shared_with(&self, part: &PushedPart) -> [f64; 2] {
        let mut shared = self.outer.shared(part);
        for kept in &self.kept {
            let stays = kept.shared(part);
            shared = [0, 1].map(|side| shared[side] - stays[side]);
        }
        // A round part that fills what stays reaches past the chords of that.
        let slivers = (self.kept.iter()).map(|kept| kept.chords_mm2).sum::<f64>();
        shared.map(|area| {
            if area > slivers {
                self.outer.if_covered(area)
            } else {
                0.0
            }
        })
    }

    /// Whether hardly any of it lies beside the faces it shares `shared_mm2` with.
    pub(super) fn is_filled_by(&self, shared_mm2: f64) -> bool {
        let area = |shape: &FlatShape| signed_area(&shape.polygon).abs();
        let kept = self.kept.iter().map(area).sum::<f64>();
        shared_mm2 >= (1.0 - LEFT_BESIDE) * (area(&self.outer) - kept)
    }

    /// Whether a push by `distance` takes all of `part` with it: an outline around a whole part
    /// was drawn around it, not on it. What stays inside the area stays of the part, too.
    pub(super) fn takes_all_of(&self, part: &PushedPart, distance: f64) -> bool {
        let along = self.outer.plane_mm;
        let depth = distance.min(0.0) - along..=distance.max(0.0) + along;
        let reach = along + self.outer.past_chords_mm;
        let taken = |[x, y, along]: [f64; 3]| {
            depth.contains(&along) && within_loop(&self.outer.polygon, [x, y], reach)
        };
        let whole = match part {
            PushedPart::Solid(package, to_shape) => (package.vertices().iter())
                .all(|vertex| taken(to_shape.transform_point(vertex.position_mm))),
            PushedPart::Box { corners, .. } => corners.iter().all(|corner| taken(*corner)),
        };
        whole && (self.kept.iter()).all(|kept| kept.shared(part) == [0.0; 2])
    }
}

/// How much of an outline may lie beside the parts it is drawn on, as a share of it. The mesh of
/// a round face leaves 2 % of it out.
const LEFT_BESIDE: f64 = 0.03;

/// The most area that lies between a piece of an outline and its chords, and how far it goes
/// past them.
fn beside_chords(segment: &ProfileSegment) -> (f64, f64) {
    match segment {
        ProfileSegment::Line { .. } | ProfileSegment::Spline { .. } => (0.0, 0.0),
        ProfileSegment::CircularArc {
            start_mm,
            end_mm,
            center_mm,
            clockwise,
        } => {
            let arc = Arc2::new(*start_mm, *end_mm, *center_mm, *clockwise);
            let step = arc.sweep.abs() / f64::from(arc.chords());
            (
                arc.radius.powi(2) / 2.0 * (step - step.sin()) * f64::from(arc.chords()),
                arc.radius * (1.0 - (step / 2.0).cos()),
            )
        }
        ProfileSegment::CubicBezier {
            start_mm,
            control_1_mm,
            control_2_mm,
            end_mm,
        } => {
            // A curve is at most an eighth of its second derivative off its chord.
            let legs = [
                [start_mm, control_1_mm],
                [control_1_mm, control_2_mm],
                [control_2_mm, end_mm],
            ];
            let legs = legs.map(|[from, to]| sub2(*to, *from));
            let reach = |[x, y]: [f64; 2]| x.hypot(y);
            let bend = (legs.windows(2))
                .map(|pair| 6.0 * reach(sub2(pair[1], pair[0])))
                .fold(0.0, f64::max);
            let length = legs.into_iter().map(reach).sum::<f64>();
            let height = bend / 8.0 / f64::from(CURVE_CHORDS).powi(2);
            (length * height, height)
        }
    }
}

/// The area of `shape` inside the convex `face`, both given by their corners in the same
/// plane and turning either way. The shape may be concave.
fn shared_area(shape: &[[f64; 2]], face: &[[f64; 2]]) -> f64 {
    let turn = signed_area(face).signum();
    let mut kept = shape.to_vec();
    for (index, &from) in face.iter().enumerate() {
        let to = face[(index + 1) % face.len()];
        let edge = [to[0] - from[0], to[1] - from[1]];
        let inside = |p: [f64; 2]| turn * (edge[0] * (p[1] - from[1]) - edge[1] * (p[0] - from[0]));
        let mut clipped = Vec::with_capacity(kept.len() + 4);
        for (index, &here) in kept.iter().enumerate() {
            let next = kept[(index + 1) % kept.len()];
            let (at_here, at_next) = (inside(here), inside(next));
            if at_here >= 0.0 {
                clipped.push(here);
            }
            if (at_here > 0.0 && at_next < 0.0) || (at_here < 0.0 && at_next > 0.0) {
                let t = at_here / (at_here - at_next);
                clipped.push([
                    here[0] + t * (next[0] - here[0]),
                    here[1] + t * (next[1] - here[1]),
                ]);
            }
        }
        kept = clipped;
    }
    signed_area(&kept).abs()
}

fn signed_area(polygon: &[[f64; 2]]) -> f64 {
    let Some(&[x, y]) = polygon.first() else {
        return 0.0;
    };
    // Measured from a corner, so a shape far from the origin loses no digits.
    let from_first = |p: [f64; 2]| [p[0] - x, p[1] - y];
    polygon
        .windows(2)
        .map(|pair| {
            let ([ax, ay], [bx, by]) = (from_first(pair[0]), from_first(pair[1]));
            (ax * by - bx * ay) / 2.0
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: [[f64; 2]; 4] = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];

    #[test]
    fn only_the_shared_part_counts_whichever_way_the_outlines_turn() {
        let triangle = [[5.0, 5.0], [25.0, 5.0], [5.0, 25.0]];
        let reversed = [triangle[2], triangle[1], triangle[0]];
        for face in [triangle, reversed] {
            assert!((shared_area(&SQUARE, &face) - 25.0).abs() < 1e-9);
        }
        assert!((shared_area(&triangle, &SQUARE) - 25.0).abs() < 1e-9);
    }

    #[test]
    fn a_turned_face_whose_rectangle_covers_the_shape_shares_nothing_with_it() {
        let turned = [[0.0, 21.0], [21.0, 0.0], [40.0, 40.0]];
        assert_eq!(shared_area(&SQUARE, &turned), 0.0);
        let beside = [[10.0, 0.0], [20.0, 0.0], [10.0, 10.0]];
        assert_eq!(shared_area(&SQUARE, &beside), 0.0);
    }

    #[test]
    fn a_concave_shape_does_not_cover_its_notch() {
        // A U open at the top; the face stands in its opening.
        let u = [
            [0.0, 0.0],
            [30.0, 0.0],
            [30.0, 30.0],
            [20.0, 30.0],
            [20.0, 10.0],
            [10.0, 10.0],
            [10.0, 30.0],
            [0.0, 30.0],
        ];
        let notch = [[12.0, 12.0], [18.0, 12.0], [15.0, 28.0]];
        assert!(shared_area(&u, &notch) < 1e-9);
        let across = [[-10.0, 20.0], [40.0, 20.0], [40.0, 25.0], [-10.0, 25.0]];
        assert!((shared_area(&u, &across) - 100.0).abs() < 1e-9);
    }
}
