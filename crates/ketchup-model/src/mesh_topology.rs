//! Topology checks on an indexed triangle mesh that stay linear-ish in its size: one
//! sort of the half-edges, then walks over plain arrays. A scanned model has millions
//! of triangles, so nothing here allocates per vertex or per edge.

use ketchup_geometry::linalg::{cross, dot, sub};

/// A `u32` vertex or half-edge as a slice index.
pub(crate) fn at(index: u32) -> usize {
    usize::try_from(index).unwrap_or(usize::MAX)
}

/// A slice index as a `u32` vertex number; the mesh limits keep it in range.
pub(crate) fn numbered(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

/// Half-edge `3 * t + k` runs from corner `k` to corner `k + 1` of triangle `t`.
fn half_edge(triangle: usize, corner: usize) -> u32 {
    numbered(3 * triangle + corner)
}

/// Why the triangles do not bound a closed, consistently oriented two-manifold.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MeshTopologyError {
    /// A corner names a vertex past the end of the vertex list.
    IndexOutOfRange { triangle: usize },
    /// Two corners of one triangle are the same vertex.
    RepeatedCorner { triangle: usize },
    /// Two triangles use the same three vertices.
    DuplicateTriangle { triangle: usize },
    /// An edge is used by one triangle, or by more than two.
    OpenEdge { vertices: [u32; 2] },
    /// The two triangles of an edge run it in the same direction.
    InconsistentOrientation { vertices: [u32; 2] },
    /// The triangles around a vertex form more than one fan (two solids touch in a point).
    NonManifoldVertex { vertex: u32 },
    /// A vertex no triangle uses.
    UnusedVertex { vertex: u32 },
}

/// The corners each check below shares: every index in range, three distinct
/// corners per triangle, no two triangles on the same three vertices.
pub fn check_triangles(
    vertex_count: usize,
    triangles: &[[u32; 3]],
) -> Result<(), MeshTopologyError> {
    for (triangle, [a, b, c]) in triangles.iter().copied().enumerate() {
        if [a, b, c].into_iter().any(|index| at(index) >= vertex_count) {
            return Err(MeshTopologyError::IndexOutOfRange { triangle });
        }
        if a == b || b == c || a == c {
            return Err(MeshTopologyError::RepeatedCorner { triangle });
        }
    }
    let mut sorted = triangles
        .iter()
        .enumerate()
        .map(|(index, triangle)| {
            let mut key = *triangle;
            key.sort_unstable();
            (key, index)
        })
        .collect::<Vec<_>>();
    sorted.sort_unstable();
    match sorted.windows(2).find(|pair| pair[0].0 == pair[1].0) {
        Some(pair) => Err(MeshTopologyError::DuplicateTriangle {
            triangle: pair[0].1.max(pair[1].1),
        }),
        None => Ok(()),
    }
}

/// Every edge shared by exactly two triangles running it in opposite directions, the
/// triangles around every vertex one fan, and every vertex used. Several separate
/// closed shells pass. Call after [`check_triangles`].
pub fn check_closed(vertex_count: usize, triangles: &[[u32; 3]]) -> Result<(), MeshTopologyError> {
    let half_edges = triangles.len() * 3;
    let mut keyed = Vec::with_capacity(half_edges);
    for (triangle, corners) in triangles.iter().enumerate() {
        for corner in 0..3 {
            let from = corners[corner];
            let to = corners[(corner + 1) % 3];
            keyed.push(((from.min(to), from.max(to)), half_edge(triangle, corner)));
        }
    }
    keyed.sort_unstable();
    let mut twin = vec![0_u32; half_edges];
    let mut position = 0;
    while position < keyed.len() {
        let key = keyed[position].0;
        let mut end = position + 1;
        while end < keyed.len() && keyed[end].0 == key {
            end += 1;
        }
        let vertices = [key.0, key.1];
        if end - position != 2 {
            return Err(MeshTopologyError::OpenEdge { vertices });
        }
        let [left, right] = [keyed[position].1, keyed[position + 1].1];
        let runs_up = |half_edge: u32| {
            let triangle = triangles[at(half_edge) / 3];
            let corner = at(half_edge) % 3;
            triangle[corner] < triangle[(corner + 1) % 3]
        };
        if runs_up(left) == runs_up(right) {
            return Err(MeshTopologyError::InconsistentOrientation { vertices });
        }
        twin[at(left)] = right;
        twin[at(right)] = left;
        position = end;
    }
    drop(keyed);

    // Around a vertex, the next triangle of its fan shares the edge entering it: the
    // twin of the half-edge leaving the vertex. Walking that cycle once must reach
    // every triangle at the vertex.
    let mut degree = vec![0_u32; vertex_count];
    let mut first_leaving = vec![u32::MAX; vertex_count];
    for (triangle, corners) in triangles.iter().enumerate() {
        for (corner, vertex) in corners.iter().enumerate() {
            degree[at(*vertex)] += 1;
            if first_leaving[at(*vertex)] == u32::MAX {
                first_leaving[at(*vertex)] = half_edge(triangle, corner);
            }
        }
    }
    for (vertex, (&degree, &start)) in (0_u32..).zip(degree.iter().zip(&first_leaving)) {
        if degree == 0 {
            return Err(MeshTopologyError::UnusedVertex { vertex });
        }
        let mut leaving = start;
        let mut walked = 0;
        loop {
            let entering = twin[at(leaving)];
            let triangle = entering / 3;
            leaving = 3 * triangle + (entering % 3 + 1) % 3;
            walked += 1;
            if leaving == start || walked > degree {
                break;
            }
        }
        if walked != degree {
            return Err(MeshTopologyError::NonManifoldVertex { vertex });
        }
    }
    Ok(())
}

/// Six times the signed volume the triangles enclose, summed with compensation so
/// millions of small terms do not lose the total.
#[must_use]
pub fn signed_volume_times_six(vertices: &[[f64; 3]], triangles: &[[u32; 3]]) -> f64 {
    let Some(origin) = vertices.first().copied() else {
        return 0.0;
    };
    let mut volume = 0.0;
    let mut compensation = 0.0;
    for triangle in triangles {
        let [p, q, r] = triangle.map(|index| sub(vertices[at(index)], origin));
        let term = dot(p, cross(q, r));
        let corrected = term - compensation;
        let next = volume + corrected;
        compensation = (next - volume) - corrected;
        volume = next;
    }
    volume
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tetrahedron() -> Vec<[u32; 3]> {
        vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]]
    }

    #[test]
    fn a_closed_tetrahedron_and_two_separate_ones_pass() {
        assert_eq!(check_closed(4, &tetrahedron()), Ok(()));
        let mut two = tetrahedron();
        two.extend(tetrahedron().into_iter().map(|t| t.map(|i| i + 4)));
        assert_eq!(check_triangles(8, &two), Ok(()));
        assert_eq!(check_closed(8, &two), Ok(()));
    }

    #[test]
    fn open_flipped_pinched_and_unused_meshes_name_the_place() {
        let open = &tetrahedron()[..3];
        assert!(matches!(
            check_closed(4, open),
            Err(MeshTopologyError::OpenEdge { .. })
        ));
        let mut flipped = tetrahedron();
        flipped[3] = [1, 3, 2];
        assert!(matches!(
            check_closed(4, &flipped),
            Err(MeshTopologyError::InconsistentOrientation { .. })
        ));
        // Two tetrahedra sharing only vertex 0.
        let mut pinched = tetrahedron();
        pinched.extend(
            tetrahedron()
                .into_iter()
                .map(|t| t.map(|i| if i == 0 { 0 } else { i + 3 })),
        );
        assert_eq!(
            check_closed(7, &pinched),
            Err(MeshTopologyError::NonManifoldVertex { vertex: 0 })
        );
        assert_eq!(
            check_closed(5, &tetrahedron()),
            Err(MeshTopologyError::UnusedVertex { vertex: 4 })
        );
    }

    #[test]
    fn bad_corners_and_duplicates_are_found_before_topology() {
        assert_eq!(
            check_triangles(3, &[[0, 1, 3]]),
            Err(MeshTopologyError::IndexOutOfRange { triangle: 0 })
        );
        assert_eq!(
            check_triangles(3, &[[0, 1, 1]]),
            Err(MeshTopologyError::RepeatedCorner { triangle: 0 })
        );
        assert_eq!(
            check_triangles(3, &[[0, 1, 2], [0, 2, 1]]),
            Err(MeshTopologyError::DuplicateTriangle { triangle: 1 })
        );
    }

    #[test]
    fn the_unit_tetrahedron_encloses_one_sixth() {
        let vertices = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        assert!((signed_volume_times_six(&vertices, &tetrahedron()) - 1.0).abs() < 1e-12);
    }
}
