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

/// The `len` entries `entry(i) = (group, item)` gathered by group with one counting pass,
/// each group's items sorted: the same order as sorting every `(group, item)` pair, but
/// linear in the mesh apart from the short per-vertex sorts. Returns the start of each
/// group (and the end of the last) and the items.
fn grouped<T: Copy + Default + Ord>(
    groups: usize,
    len: usize,
    entry: impl Fn(usize) -> (u32, T),
) -> (Vec<u32>, Vec<T>) {
    let mut starts = vec![0_u32; groups + 1];
    for index in 0..len {
        starts[at(entry(index).0) + 1] += 1;
    }
    for group in 0..groups {
        starts[group + 1] += starts[group];
    }
    let mut next = starts[..groups].to_vec();
    let mut items = vec![T::default(); len];
    for index in 0..len {
        let (group, item) = entry(index);
        let slot = &mut next[at(group)];
        items[at(*slot)] = item;
        *slot += 1;
    }
    for group in starts.windows(2) {
        items[at(group[0])..at(group[1])].sort_unstable();
    }
    (starts, items)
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
    // Grouped by the lowest corner, the rest of the corner set and the triangle number.
    let (starts, sorted) = grouped(vertex_count, triangles.len(), |index| {
        let mut key = triangles[index];
        key.sort_unstable();
        (key[0], ([key[1], key[2]], numbered(index)))
    });
    for group in starts.windows(2) {
        if let Some(pair) = sorted[at(group[0])..at(group[1])]
            .windows(2)
            .find(|pair| pair[0].0 == pair[1].0)
        {
            return Err(MeshTopologyError::DuplicateTriangle {
                triangle: at(pair[0].1.max(pair[1].1)),
            });
        }
    }
    Ok(())
}

/// Every edge shared by exactly two triangles running it in opposite directions, the
/// triangles around every vertex one fan, and every vertex used. Several separate
/// closed shells pass. Call after [`check_triangles`].
pub fn check_closed(vertex_count: usize, triangles: &[[u32; 3]]) -> Result<(), MeshTopologyError> {
    let half_edges = triangles.len() * 3;
    // Each half-edge under its lower vertex, keyed by its upper vertex and its number.
    let (starts, keyed) = grouped(vertex_count, half_edges, |index| {
        let corners = triangles[index / 3];
        let from = corners[index % 3];
        let to = corners[(index % 3 + 1) % 3];
        (from.min(to), (from.max(to), numbered(index)))
    });
    let runs_up = |half_edge: u32| {
        let triangle = triangles[at(half_edge) / 3];
        let corner = at(half_edge) % 3;
        triangle[corner] < triangle[(corner + 1) % 3]
    };
    let mut twin = vec![0_u32; half_edges];
    for (low, group) in (0_u32..).zip(starts.windows(2)) {
        let keyed = &keyed[at(group[0])..at(group[1])];
        let mut position = 0;
        while position < keyed.len() {
            let high = keyed[position].0;
            let mut end = position + 1;
            while end < keyed.len() && keyed[end].0 == high {
                end += 1;
            }
            let vertices = [low, high];
            if end - position != 2 {
                return Err(MeshTopologyError::OpenEdge { vertices });
            }
            let [left, right] = [keyed[position].1, keyed[position + 1].1];
            if runs_up(left) == runs_up(right) {
                return Err(MeshTopologyError::InconsistentOrientation { vertices });
            }
            twin[at(left)] = right;
            twin[at(right)] = left;
            position = end;
        }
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
    fn the_duplicate_and_open_edge_named_are_the_lowest_by_vertex() {
        // The duplicates on vertices 0..2 come after those on 3..5 by triangle number.
        assert_eq!(
            check_triangles(6, &[[3, 4, 5], [0, 1, 2], [5, 4, 3], [2, 1, 0]]),
            Err(MeshTopologyError::DuplicateTriangle { triangle: 3 })
        );
        // Two separate open triangles: the reported edge is the lowest pair of vertices.
        assert_eq!(
            check_closed(6, &[[3, 4, 5], [0, 2, 1]]),
            Err(MeshTopologyError::OpenEdge { vertices: [0, 1] })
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
