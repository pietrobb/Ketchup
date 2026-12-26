//! The outline of a flat face of an exact body as lines and arcs, and which B-rep edge a
//! side of a body's mesh belongs to.
use crate::document::{SpatialPathSegment, Transform};
use crate::exact_product::{ExactBRepGraphEdgeEvidence, ExactBodyPackage};
use crate::mesh_topology::at;
use crate::path_chain::{self, arc_between};
use crate::tolerance::{
    ACCUMULATED_ROUNDING, APPROXIMATION, DEFAULT_LINEAR_TOLERANCE_MM, PICK_MATCH_MM,
};
use ketchup_geometry::linalg::{add, cross, distance, dot, length, normalize, scale, sub};
use std::collections::{BTreeMap, BTreeSet};

/// The outlines of a flat face, in the coordinates of its body.
#[derive(Clone, Debug, PartialEq)]
pub struct FaceOutline {
    /// Out of the body.
    pub normal: [f64; 3],
    /// The outer outline, closed, anticlockwise seen from outside.
    pub outer: Vec<SpatialPathSegment>,
    /// The outlines of its holes, clockwise seen from outside.
    pub holes: Vec<Vec<SpatialPathSegment>>,
}

impl FaceOutline {
    /// The outlines where `placement` puts the body; `None` when it stretches one of their
    /// arcs to none. In a mirror they run round the other way.
    #[must_use]
    pub fn placed(&self, placement: &Transform) -> Option<Self> {
        let across = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            .map(|axis| cross(self.normal, axis))
            .into_iter()
            .max_by(|a, b| length(*a).total_cmp(&length(*b)))?;
        let [x, y, out] = [across, cross(self.normal, across), self.normal]
            .map(|way| placement.transform_vector(way));
        let normal = normalize(cross(x, y))?;
        let turned = dot(normal, out) < 0.0;
        let placed = |pieces: &[SpatialPathSegment]| {
            (pieces.iter())
                .map(|piece| path_chain::placed(piece, placement))
                .collect::<Option<Vec<_>>>()
        };
        Some(Self {
            normal: if turned { scale(normal, -1.0) } else { normal },
            outer: placed(&self.outer)?,
            holes: (self.holes.iter().map(|hole| placed(hole))).collect::<Option<_>>()?,
        })
    }
}

/// Why a face has no outline of lines and arcs.
#[derive(Clone, Debug, PartialEq)]
pub enum FaceOutlineRefusal {
    NotPlanar,
    /// The body does not say which of its edges the face ends at.
    NotEvaluated,
    /// The face ends at a curve that is neither a line nor an arc.
    CurvedEdge {
        kind: String,
    },
}

/// Which B-rep edge a side of a body's mesh belongs to.
pub struct EdgeMatcher<'a> {
    evidence: &'a [ExactBRepGraphEdgeEvidence],
    faces: Vec<BTreeSet<u32>>,
    /// The edges of each face: a drilled solid has thousands of mesh edges and hundreds of
    /// B-rep edges, so testing every pair took ~0.1 s.
    by_face: BTreeMap<u32, Vec<usize>>,
}

impl<'a> EdgeMatcher<'a> {
    #[must_use]
    pub fn new(evidence: &'a [ExactBRepGraphEdgeEvidence]) -> Self {
        let faces: Vec<BTreeSet<u32>> = evidence
            .iter()
            .map(|edge| edge.adjacent_face_ordinals.iter().copied().collect())
            .collect();
        let mut by_face = BTreeMap::<u32, Vec<usize>>::new();
        for (index, faces) in faces.iter().enumerate() {
            for face in faces {
                by_face.entry(*face).or_default().push(index);
            }
        }
        Self {
            evidence,
            faces,
            by_face,
        }
    }

    /// The one edge between `faces` a side of the mesh with these ends may be on; `None`
    /// when several may be meant. The ends of a line may lie on an arc over it, so a line
    /// goes before an arc and both before a curve only its bounds are known of.
    #[must_use]
    pub fn edge_of(
        &self,
        faces: &BTreeSet<u32>,
        ends: [[f64; 3]; 2],
    ) -> Option<&'a ExactBRepGraphEdgeEvidence> {
        let candidates = faces
            .first()
            .and_then(|face| self.by_face.get(face))
            .map_or(&[][..], Vec::as_slice);
        let mut matches = candidates
            .iter()
            .filter(|index| faces.is_subset(&self.faces[**index]))
            .map(|index| &self.evidence[*index])
            .filter(|edge| ends.iter().all(|end| may_be_on(edge, *end)) && runs_as(edge, ends))
            .collect::<Vec<_>>();
        let rank = |edge: &ExactBRepGraphEdgeEvidence| match edge.curve_kind.as_str() {
            "line" => 0,
            "circle" => 1,
            _ => 2,
        };
        let best = matches.iter().map(|edge| rank(edge)).min()?;
        matches.retain(|edge| rank(edge) == best);
        (matches.len() == 1).then(|| matches[0])
    }
}

/// Whether a point of a mesh is within the bounds of an edge and as far from its centre as
/// it is round: a hole lies within the bounds of the round edge about it.
fn may_be_on(edge: &ExactBRepGraphEdgeEvidence, point: [f64; 3]) -> bool {
    let within = (0..3).all(|axis| {
        point[axis] >= edge.bounds_mm[0][axis] - APPROXIMATION
            && point[axis] <= edge.bounds_mm[1][axis] + APPROXIMATION
    });
    within
        && match (edge.circle_radius_mm, edge.axis_origin_mm) {
            (Some(radius), Some(center)) => {
                (distance(point, center) - radius).abs() <= DEFAULT_LINEAR_TOLERANCE_MM
            }
            _ => true,
        }
}

/// Whether a side with these ends lies on the line through the middle of a straight edge: the
/// legs of a triangle lie within the bounds of its slanted side.
fn runs_as(edge: &ExactBRepGraphEdgeEvidence, [from, to]: [[f64; 3]; 2]) -> bool {
    let across = || {
        let along = normalize(sub(to, from))?;
        Some(length(cross(sub(edge.centroid_mm, from), along)))
    };
    edge.curve_kind != "line" || across().is_none_or(|across| across <= APPROXIMATION)
}

/// The outlines of one face of an exact body.
///
/// # Errors
/// When the face is not flat, ends at another curve than lines and arcs, or the body has no
/// evidence of its edges.
pub fn face_outline(
    package: &ExactBodyPackage,
    face_ordinal: u32,
) -> Result<FaceOutline, FaceOutlineRefusal> {
    outline_of_mesh(
        &face_triangles(package, face_ordinal),
        face_ordinal,
        package.edge_evidence(),
    )
}

/// An edge of an exact body as the line or arc it is, a full circle as two halves.
///
/// # Errors
/// When it is another curve or the body has no evidence of it.
pub fn edge_pieces(
    package: &ExactBodyPackage,
    edge_ordinal: u32,
) -> Result<Vec<SpatialPathSegment>, FaceOutlineRefusal> {
    let evidence = package.edge_evidence();
    let edge = (evidence.iter())
        .find(|edge| edge.edge_ordinal == edge_ordinal)
        .ok_or(FaceOutlineRefusal::NotEvaluated)?;
    // Round a face the mesh may have several borders; the edge is on one of them.
    (edge.adjacent_face_ordinals.iter())
        .find_map(|face| edge_in_mesh(&face_triangles(package, *face), *face, edge, evidence))
        .unwrap_or(Err(FaceOutlineRefusal::NotEvaluated))
}

fn face_triangles(package: &ExactBodyPackage, face_ordinal: u32) -> Vec<[[f64; 3]; 3]> {
    package
        .triangles()
        .iter()
        .enumerate()
        .filter(|(index, _)| package.triangle_face_ordinal(*index) == Some(face_ordinal))
        .map(|(_, triangle)| {
            triangle
                .vertex_indices
                .map(|index| package.vertices()[at(index)].position_mm)
        })
        .collect()
}

/// `edge` where the border of a face runs along it; `None` when it does nowhere.
fn edge_in_mesh(
    triangles: &[[[f64; 3]; 3]],
    face_ordinal: u32,
    edge: &ExactBRepGraphEdgeEvidence,
    evidence: &[ExactBRepGraphEdgeEvidence],
) -> Option<Result<Vec<SpatialPathSegment>, FaceOutlineRefusal>> {
    let matcher = EdgeMatcher::new(evidence);
    let face = BTreeSet::from([face_ordinal]);
    let on_edge = |ends| {
        (matcher.edge_of(&face, ends)).is_some_and(|on| on.edge_ordinal == edge.edge_ordinal)
    };
    let axis = edge.unit_axis_direction.unwrap_or([0.0, 0.0, 1.0]);
    border_loops(triangles).into_iter().find_map(|corners| {
        let count = corners.len();
        let corner = |index: usize| corners[index % count];
        let sides = (0..count)
            .map(|side| on_edge([corner(side), corner(side + 1)]))
            .collect::<Vec<_>>();
        let first = (0..count).find(|side| sides[*side] && !sides[(side + count - 1) % count]);
        let Some(first) = first else {
            return sides
                .first()?
                .then(|| round_pieces(edge, corner(0), corner(1), axis));
        };
        let along = (0..count).take_while(|step| sides[(first + step) % count]);
        let ends = [corner(first), corner(first + along.count())];
        Some(piece_along(edge, ends[0], corner(first + 1), ends[1], axis).map(|piece| vec![piece]))
    })
}

/// A corner of the mesh, told apart by its exact coordinates.
type Corner = [u64; 3];

fn outline_of_mesh(
    triangles: &[[[f64; 3]; 3]],
    face_ordinal: u32,
    evidence: &[ExactBRepGraphEdgeEvidence],
) -> Result<FaceOutline, FaceOutlineRefusal> {
    let normal = flat_normal(triangles).ok_or(FaceOutlineRefusal::NotPlanar)?;
    let matcher = EdgeMatcher::new(evidence);
    let face = BTreeSet::from([face_ordinal]);
    let mut loops = border_loops(triangles)
        .into_iter()
        .map(|corners| {
            let pieces = loop_pieces(&corners, normal, |ends| matcher.edge_of(&face, ends))?;
            Ok((area_about(&corners, normal), pieces))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let outer = (0..loops.len())
        .max_by(|a, b| loops[*a].0.abs().total_cmp(&loops[*b].0.abs()))
        .ok_or(FaceOutlineRefusal::NotEvaluated)?;
    let (_, outer) = loops.swap_remove(outer);
    Ok(FaceOutline {
        normal,
        outer,
        holes: loops.into_iter().map(|(_, pieces)| pieces).collect(),
    })
}

/// The outward normal of a face all of whose corners lie in one plane.
fn flat_normal(triangles: &[[[f64; 3]; 3]]) -> Option<[f64; 3]> {
    let across = triangles.iter().fold([0.0; 3], |sum, [a, b, c]| {
        add(sum, cross(sub(*b, *a), sub(*c, *a)))
    });
    let normal = normalize(across)?;
    let corners = triangles.as_flattened();
    let reach = corners
        .as_flattened()
        .iter()
        .fold(1.0, |reach: f64, value| reach.max(value.abs()));
    let first = *corners.first()?;
    corners
        .iter()
        .all(|corner| dot(sub(*corner, first), normal).abs() <= reach * ACCUMULATED_ROUNDING)
        .then_some(normal)
}

/// The closed rows of corners a face ends at: the sides only one of its triangles has. The
/// face is on their left.
#[must_use]
pub fn border_loops(triangles: &[[[f64; 3]; 3]]) -> Vec<Vec<[f64; 3]>> {
    let bits = |point: [f64; 3]| point.map(|value| (value + 0.0).to_bits());
    let mut sides = BTreeMap::<[Corner; 2], [[f64; 3]; 2]>::new();
    for [a, b, c] in triangles {
        for [from, to] in [[*a, *b], [*b, *c], [*c, *a]] {
            let [from_bits, to_bits] = [bits(from), bits(to)];
            // The triangle on the other side has it the other way round.
            if sides.remove(&[to_bits, from_bits]).is_none() {
                sides.insert([from_bits, to_bits], [from, to]);
            }
        }
    }
    let mut onward = BTreeMap::<Corner, Vec<[[f64; 3]; 2]>>::new();
    for ([from, _], side) in sides {
        onward.entry(from).or_default().push(side);
    }
    let mut loops = Vec::new();
    while let Some([first, second]) = onward.values_mut().find_map(Vec::pop) {
        let mut corners = vec![first];
        let mut at = second;
        while bits(at) != bits(first) {
            corners.push(at);
            let Some([_, next]) = onward.get_mut(&bits(at)).and_then(Vec::pop) else {
                break;
            };
            at = next;
        }
        loops.push(corners);
    }
    loops
}

/// Twice the area a row of corners goes round, negative clockwise about `normal`.
fn area_about(corners: &[[f64; 3]], normal: [f64; 3]) -> f64 {
    let Some(first) = corners.first() else {
        return 0.0;
    };
    corners
        .windows(2)
        .map(|side| dot(cross(sub(side[0], *first), sub(side[1], *first)), normal))
        .sum()
}

/// One piece for each B-rep edge a closed row of corners runs along.
fn loop_pieces<'a>(
    corners: &[[f64; 3]],
    normal: [f64; 3],
    edge_of: impl Fn([[f64; 3]; 2]) -> Option<&'a ExactBRepGraphEdgeEvidence>,
) -> Result<Vec<SpatialPathSegment>, FaceOutlineRefusal> {
    let count = corners.len();
    let corner = |index: usize| corners[index % count];
    let edges = (0..count)
        .map(|side| {
            edge_of([corner(side), corner(side + 1)]).ok_or(FaceOutlineRefusal::NotEvaluated)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let begins = (0..count)
        .filter(|side| edges[*side].edge_ordinal != edges[(side + count - 1) % count].edge_ordinal)
        .collect::<Vec<_>>();
    let Some(first) = begins.first() else {
        let edge = edges.first().ok_or(FaceOutlineRefusal::NotEvaluated)?;
        return round_pieces(edge, corners[0], corners[1 % count], normal);
    };
    let ends = begins.iter().skip(1).copied().chain([first + count]);
    begins
        .iter()
        .zip(ends)
        .map(|(start, end)| {
            let (from, onward, to) = (corner(*start), corner(start + 1), corner(end));
            piece_along(edges[*start], from, onward, to, normal)
        })
        .collect()
}

/// The piece along `edge` from one corner to another, setting off towards `onward`.
fn piece_along(
    edge: &ExactBRepGraphEdgeEvidence,
    from: [f64; 3],
    onward: [f64; 3],
    to: [f64; 3],
    normal: [f64; 3],
) -> Result<SpatialPathSegment, FaceOutlineRefusal> {
    match (edge.curve_kind.as_str(), edge.axis_origin_mm) {
        ("line", _) => {
            // The mesh stops short of an end the evidence has.
            if (distance(from, to) - edge.length_mm).abs() > PICK_MATCH_MM {
                return Err(FaceOutlineRefusal::NotEvaluated);
            }
            Ok(SpatialPathSegment::Line {
                start_mm: from,
                end_mm: to,
            })
        }
        ("circle", Some(center)) => {
            let turn = dot(cross(sub(from, center), sub(onward, center)), normal);
            Ok(arc_between(from, to, center, normal, turn < 0.0))
        }
        (kind, _) => Err(FaceOutlineRefusal::CurvedEdge {
            kind: kind.to_owned(),
        }),
    }
}

/// The two halves of a full circle that starts at `from` towards `onward`.
fn round_pieces(
    edge: &ExactBRepGraphEdgeEvidence,
    from: [f64; 3],
    onward: [f64; 3],
    normal: [f64; 3],
) -> Result<Vec<SpatialPathSegment>, FaceOutlineRefusal> {
    let Some(center) = edge.axis_origin_mm.filter(|_| edge.curve_kind == "circle") else {
        return Err(FaceOutlineRefusal::CurvedEdge {
            kind: edge.curve_kind.clone(),
        });
    };
    let away = sub(from, center);
    let flat = sub(away, scale(normal, dot(away, normal)));
    let opposite = sub(from, scale(flat, 2.0));
    if length(flat) <= DEFAULT_LINEAR_TOLERANCE_MM {
        return Err(FaceOutlineRefusal::NotEvaluated);
    }
    Ok(vec![
        piece_along(edge, from, onward, opposite, normal)?,
        piece_along(
            edge,
            opposite,
            sub(scale(center, 2.0), onward),
            from,
            normal,
        )?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path_chain::length_of;
    use std::f64::consts::PI;

    const FACE: u32 = 7;

    fn point([x, y]: [f64; 2]) -> [f64; 3] {
        [x, y, 5.0]
    }

    fn edge(ordinal: u32, kind: &str, points: &[[f64; 2]]) -> ExactBRepGraphEdgeEvidence {
        let bound = |pick: fn(f64, f64) -> f64, from: f64| {
            let of = |axis: usize| points.iter().map(|point| point[axis]).fold(from, pick);
            [of(0), of(1), 5.0]
        };
        let length = points
            .windows(2)
            .map(|side| distance(point(side[0]), point(side[1])))
            .sum();
        ExactBRepGraphEdgeEvidence {
            edge_ordinal: ordinal,
            curve_kind: kind.to_owned(),
            length_mm: length,
            centroid_mm: point([0, 1].map(|axis| {
                let of = |point: &[f64; 2]| point[axis];
                (points.first().map_or(0.0, of) + points.last().map_or(0.0, of)) * 0.5
            })),
            bounds_mm: [
                bound(f64::min, f64::INFINITY),
                bound(f64::max, f64::NEG_INFINITY),
            ],
            closed: points.first() == points.last(),
            circle_radius_mm: None,
            axis_origin_mm: None,
            unit_axis_direction: None,
            adjacent_face_ordinals: vec![FACE, 100 + ordinal],
        }
    }

    fn round(
        ordinal: u32,
        points: &[[f64; 2]],
        center: [f64; 2],
        radius: f64,
    ) -> ExactBRepGraphEdgeEvidence {
        ExactBRepGraphEdgeEvidence {
            circle_radius_mm: Some(radius),
            axis_origin_mm: Some(point(center)),
            unit_axis_direction: Some([0.0, 0.0, 1.0]),
            ..edge(ordinal, "circle", points)
        }
    }

    /// Points on a circle from one angle to another, in degrees.
    fn turn(center: [f64; 2], radius: f64, from: f64, to: f64) -> Vec<[f64; 2]> {
        (0..=16)
            .map(|step| {
                let angle = (from + (to - from) * f64::from(step) / 16.0).to_radians();
                [
                    center[0] + radius * angle.cos(),
                    center[1] + radius * angle.sin(),
                ]
            })
            .collect()
    }

    /// Triangles from the first corner of a convex outline.
    fn fan(outline: &[[f64; 2]]) -> Vec<[[f64; 3]; 3]> {
        (1..outline.len() - 1)
            .map(|index| [outline[0], outline[index], outline[index + 1]].map(point))
            .collect()
    }

    fn perimeter(pieces: &[SpatialPathSegment]) -> f64 {
        for (index, piece) in pieces.iter().enumerate() {
            assert_eq!(
                piece.end_mm(),
                pieces[(index + 1) % pieces.len()].start_mm()
            );
        }
        pieces.iter().map(|piece| length_of(piece).unwrap()).sum()
    }

    const BOX: [[f64; 2]; 4] = [[0.0, 0.0], [100.0, 0.0], [100.0, 60.0], [0.0, 60.0]];

    fn sides(corners: &[[f64; 2]]) -> Vec<ExactBRepGraphEdgeEvidence> {
        (0..corners.len())
            .map(|side| {
                let ends = [corners[side], corners[(side + 1) % corners.len()]];
                edge(u32::try_from(side).unwrap(), "line", &ends)
            })
            .collect()
    }

    #[test]
    fn the_face_of_a_box_has_four_sides() {
        let outline = outline_of_mesh(&fan(&BOX), FACE, &sides(&BOX)).unwrap();
        assert_eq!(outline.normal, [0.0, 0.0, 1.0]);
        assert_eq!(outline.outer.len(), 4);
        assert!(outline.holes.is_empty());
        assert_eq!(perimeter(&outline.outer), 320.0);
    }

    /// Stretched, turned and mirrored the normal still points out of the body; a round end
    /// stretched along one way is round no more.
    #[test]
    fn a_placed_outline_keeps_facing_out() {
        let stretched = |x: f64| {
            // The z of the face is the x of the model, its x the y and its y the z.
            let rows = [
                [0.0, 0.0, 1.0, 0.0],
                [x, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
            ];
            let rows = [rows.as_flattened(), &[0.0, 0.0, 0.0, 1.0]].concat();
            Transform::from_matrix(rows.try_into().unwrap()).unwrap()
        };
        let flat = outline_of_mesh(&fan(&BOX), FACE, &sides(&BOX)).unwrap();
        for x in [1.0, -1.0, 2.0] {
            let placed = flat.placed(&stretched(x)).unwrap();
            assert_eq!(placed.normal, [1.0, 0.0, 0.0], "{x}");
            assert_eq!(perimeter(&placed.outer), 200.0 * x.abs() + 120.0);
        }
        let ring = turn([0.0, 0.0], 25.0, 0.0, 360.0);
        let evidence = [round(3, &ring, [0.0, 0.0], 25.0)];
        let round = outline_of_mesh(&fan(&ring[..16]), FACE, &evidence).unwrap();
        assert!(round.placed(&stretched(-1.0)).is_some());
        assert_eq!(round.placed(&stretched(2.0)), None);
    }

    #[test]
    fn a_round_hole_is_an_outline_of_its_own() {
        // The ring between the box and the hole, as quads from the hole's points outwards.
        let hole = turn([50.0, 30.0], 10.0, 0.0, 360.0);
        let mut hole = hole[..16].to_vec();
        hole.rotate_left(2);
        let corner = |quarter: usize| [BOX[2], BOX[3], BOX[0], BOX[1]][quarter % 4];
        let mut triangles = Vec::new();
        for quarter in 0..4 {
            // `hole` begins at 45 degrees, under the corner at the upper right.
            for step in 0..4 {
                let from = hole[quarter * 4 + step];
                let to = hole[(quarter * 4 + step + 1) % 16];
                triangles.push([from, corner(quarter), to].map(point));
            }
            let next = hole[(quarter * 4 + 4) % 16];
            triangles.push([corner(quarter), corner(quarter + 1), next].map(point));
        }
        let mut evidence = sides(&BOX);
        let ring = turn([50.0, 30.0], 10.0, 0.0, 360.0);
        evidence.push(round(9, &ring, [50.0, 30.0], 10.0));
        let outline = outline_of_mesh(&triangles, FACE, &evidence).unwrap();
        assert_eq!(perimeter(&outline.outer), 320.0);
        let [hole] = &outline.holes[..] else {
            panic!("one hole, not {}", outline.holes.len());
        };
        assert_eq!(hole.len(), 2);
        assert!((perimeter(hole) - 20.0 * PI).abs() < 1.0e-9);
        assert!(hole.iter().all(|half| matches!(
            half,
            SpatialPathSegment::CircularArc {
                clockwise: true,
                ..
            }
        )));
    }

    #[test]
    fn rounded_corners_are_arcs() {
        let right = turn([90.0, 50.0], 10.0, 0.0, 90.0);
        let left = turn([10.0, 50.0], 10.0, 90.0, 180.0);
        let outline = [&[BOX[0], BOX[1]][..], &right, &left].concat();
        let evidence = [
            edge(0, "line", &[BOX[0], BOX[1]]),
            edge(1, "line", &[BOX[1], right[0]]),
            round(2, &right, [90.0, 50.0], 10.0),
            edge(3, "line", &[right[16], left[0]]),
            round(4, &left, [10.0, 50.0], 10.0),
            edge(5, "line", &[left[16], BOX[0]]),
        ];
        let outline = outline_of_mesh(&fan(&outline), FACE, &evidence).unwrap();
        assert_eq!(outline.outer.len(), 6);
        let expected = 100.0 + 2.0 * 50.0 + 80.0 + 10.0 * PI;
        assert!((perimeter(&outline.outer) - expected).abs() < 1.0e-9);
    }

    #[test]
    fn the_round_end_of_a_cylinder_is_two_halves() {
        let ring = turn([0.0, 0.0], 25.0, 0.0, 360.0);
        let evidence = [round(3, &ring, [0.0, 0.0], 25.0)];
        let outline = outline_of_mesh(&fan(&ring[..16]), FACE, &evidence).unwrap();
        assert_eq!(outline.outer.len(), 2);
        assert!((perimeter(&outline.outer) - 50.0 * PI).abs() < 1.0e-9);
    }

    #[test]
    fn a_side_within_the_bounds_of_another_edge_is_not_part_of_it() {
        let wedge = [[0.0, 0.0], [40.0, 0.0], [0.0, 30.0]];
        let outline = outline_of_mesh(&fan(&wedge), FACE, &sides(&wedge)).unwrap();
        assert_eq!(outline.outer.len(), 3);
        assert_eq!(perimeter(&outline.outer), 120.0);

        let half = turn([0.0, 0.0], 20.0, 0.0, 180.0);
        let evidence = [
            round(1, &half, [0.0, 0.0], 20.0),
            edge(2, "line", &[half[16], half[0]]),
        ];
        let outline = outline_of_mesh(&fan(&half), FACE, &evidence).unwrap();
        assert_eq!(outline.outer.len(), 2);
        assert!((perimeter(&outline.outer) - 40.0 - 20.0 * PI).abs() < 1.0e-9);
    }

    #[test]
    fn one_edge_is_read_off_the_border_it_is_on() {
        let half = turn([0.0, 0.0], 20.0, 0.0, 180.0);
        let line = [half[16], half[0]];
        let evidence = [
            round(1, &half, [0.0, 0.0], 20.0),
            edge(2, "line", &line),
            edge(3, "line", &BOX[..2]),
        ];
        let read = |edge: usize| {
            edge_in_mesh(&fan(&half), FACE, &evidence[edge], &evidence).map(Result::unwrap)
        };
        let length =
            |pieces: Vec<SpatialPathSegment>| pieces.iter().filter_map(length_of).sum::<f64>();
        assert!((read(0).map(length).unwrap() - 20.0 * PI).abs() < 1.0e-9);
        assert_eq!(read(1).map(length), Some(40.0));
        assert_eq!(read(2), None);

        let ring = turn([0.0, 0.0], 25.0, 0.0, 360.0);
        let whole = [round(3, &ring, [0.0, 0.0], 25.0)];
        let whole = edge_in_mesh(&fan(&ring[..16]), FACE, &whole[0], &whole);
        assert_eq!(whole.map(|pieces| pieces.unwrap().len()), Some(2));
    }

    #[test]
    fn other_curves_bent_faces_and_missing_evidence_are_refused() {
        let ring = turn([0.0, 0.0], 25.0, 0.0, 360.0);
        let oval = ring.iter().map(|[x, y]| [*x, y * 0.5]).collect::<Vec<_>>();
        let evidence = [edge(3, "ellipse", &oval)];
        assert_eq!(
            outline_of_mesh(&fan(&oval[..16]), FACE, &evidence),
            Err(FaceOutlineRefusal::CurvedEdge {
                kind: "ellipse".to_owned()
            })
        );
        assert_eq!(
            outline_of_mesh(&fan(&BOX), FACE, &sides(&BOX)[..3]),
            Err(FaceOutlineRefusal::NotEvaluated)
        );
        let mut bent = fan(&BOX);
        bent[1][2][2] += 0.01;
        assert_eq!(
            outline_of_mesh(&bent, FACE, &sides(&BOX)),
            Err(FaceOutlineRefusal::NotPlanar)
        );
    }
}
