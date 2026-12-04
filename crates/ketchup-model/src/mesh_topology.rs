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

/// The shell of each triangle, the triangles joined by their shared vertices, and the
/// number of shells.
fn shell_of_triangles(vertex_count: usize, triangles: &[[u32; 3]]) -> (Vec<u32>, usize) {
    let mut parent = (0..numbered(vertex_count)).collect::<Vec<_>>();
    let root = |parent: &mut [u32], mut vertex: u32| {
        while parent[at(vertex)] != vertex {
            let up = parent[at(parent[at(vertex)])];
            parent[at(vertex)] = up;
            vertex = up;
        }
        vertex
    };
    for [a, b, c] in triangles.iter().copied() {
        let a = root(&mut parent, a);
        for other in [b, c] {
            let other = root(&mut parent, other);
            if other != a {
                parent[at(other)] = a;
            }
        }
    }
    let mut number = vec![u32::MAX; vertex_count];
    let mut shells = 0;
    let shell = triangles
        .iter()
        .map(|triangle| {
            let slot = &mut number[at(root(&mut parent, triangle[0]))];
            if *slot == u32::MAX {
                *slot = numbered(shells);
                shells += 1;
            }
            *slot
        })
        .collect();
    (shell, shells)
}

/// Whether the ray from `point` along `direction` crosses the triangle `corners`
/// (Möller–Trumbore), ahead of the point.
fn ray_crosses(point: [f64; 3], direction: [f64; 3], corners: [[f64; 3]; 3]) -> bool {
    let first = sub(corners[1], corners[0]);
    let second = sub(corners[2], corners[0]);
    let normal = cross(direction, second);
    let determinant = dot(first, normal);
    if determinant == 0.0 {
        return false;
    }
    let offset = sub(point, corners[0]);
    let u = dot(offset, normal) / determinant;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let lever = cross(offset, first);
    let v = dot(direction, lever) / determinant;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    dot(second, lever) / determinant > 0.0
}

/// What [`inverted_free_shell`] found.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShellCheck {
    /// Every shell wound inwards lies in the material of others: a cavity.
    Sound,
    /// A shell, by its first triangle, wound inwards that lies in no material of others.
    Inverted(usize),
    /// So many shells wound inwards, in so many others, that telling where each lies would
    /// take past about a second.
    TooManyShells,
}

/// The most ray-triangle tests and shells looked at [`inverted_free_shell`] makes.
const MAX_SHELL_WORK: usize = 8 * ketchup_tolerance::limits::MESH_TRIANGLES;

/// The first shell of a closed mesh, by its first triangle, that is wound inwards and lies
/// in the material of no other shell: no cavity of a solid but a solid turned inside out.
/// Review 2026-12-02 R1202ac-STL-1302: only the volume of all shells together was checked,
/// so a small inverted shell beside a larger sound one passed; and lying in another shell
/// is not lying in material, as a ball turned inside out in a cavity does not. Call after
/// [`check_closed`].
#[must_use]
pub fn inverted_free_shell(vertices: &[[f64; 3]], triangles: &[[u32; 3]]) -> ShellCheck {
    let (shell, shells) = shell_of_triangles(vertices.len(), triangles);
    if shells < 2 {
        return ShellCheck::Sound;
    }
    let mut volume = vec![0.0; shells];
    let mut low = vec![[f64::INFINITY; 3]; shells];
    let mut high = vec![[f64::NEG_INFINITY; 3]; shells];
    let mut first = vec![usize::MAX; shells];
    let origin = vertices[0];
    for (index, (triangle, &number)) in triangles.iter().zip(&shell).enumerate() {
        let number = at(number);
        let corners = triangle.map(|corner| vertices[at(corner)]);
        let [p, q, r] = corners.map(|corner| sub(corner, origin));
        volume[number] += dot(p, cross(q, r));
        for corner in corners {
            for axis in 0..3 {
                low[number][axis] = low[number][axis].min(corner[axis]);
                high[number][axis] = high[number][axis].max(corner[axis]);
            }
        }
        first[number] = first[number].min(index);
    }
    let (starts, members) = grouped(shells, triangles.len(), |index| {
        (shell[index], numbered(index))
    });
    // A generic direction, so the ray meets no edge of a gridded mesh.
    let direction = [1.0, 0.003_141_592_7, 0.002_718_281_8];
    let mut work = 0_usize;
    for inner in (0..shells).filter(|&inner| volume[inner] < 0.0) {
        let point = vertices[at(triangles[first[inner]][0])];
        // How many times the other shells wind about the point: at least once in material,
        // and none in a cavity or outside every solid.
        let mut winding = 0_i64;
        work = work.saturating_add(shells);
        if work > MAX_SHELL_WORK {
            return ShellCheck::TooManyShells;
        }
        for outer in (0..shells).filter(|&outer| {
            outer != inner
                && (0..3).all(|axis| {
                    low[outer][axis] <= low[inner][axis] && high[inner][axis] <= high[outer][axis]
                })
        }) {
            let own = &members[at(starts[outer])..at(starts[outer + 1])];
            work = work.saturating_add(own.len());
            if work > MAX_SHELL_WORK {
                return ShellCheck::TooManyShells;
            }
            let crossings = own
                .iter()
                .filter(|&&index| {
                    let corners = triangles[at(index)].map(|corner| vertices[at(corner)]);
                    ray_crosses(point, direction, corners)
                })
                .count();
            if crossings % 2 == 1 {
                winding += if volume[outer] < 0.0 { -1 } else { 1 };
            }
        }
        if winding < 1 {
            return ShellCheck::Inverted(first[inner]);
        }
    }
    ShellCheck::Sound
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

    /// R1202ac-STL-1302: an inverted tetrahedron inside a sound one is its cavity; beside
    /// it, a solid turned inside out, named by its first triangle.
    #[test]
    fn an_inverted_shell_is_a_cavity_inside_another_and_refused_beside_it() {
        let corners = |at: [f64; 3], size: f64| {
            [
                at,
                [at[0] + size, at[1], at[2]],
                [at[0], at[1] + size, at[2]],
                [at[0], at[1], at[2] + size],
            ]
        };
        let inverted = tetrahedron()
            .into_iter()
            .map(|[a, b, c]| [a + 4, c + 4, b + 4]);
        let mut triangles = tetrahedron();
        triangles.extend(inverted);
        let mut cavity = corners([0.0; 3], 10.0).to_vec();
        cavity.extend(corners([1.0; 3], 1.0));
        assert!(signed_volume_times_six(&cavity, &triangles) > 0.0);
        assert_eq!(inverted_free_shell(&cavity, &triangles), ShellCheck::Sound);

        let mut beside = corners([0.0; 3], 10.0).to_vec();
        beside.extend(corners([20.0; 3], 1.0));
        assert!(signed_volume_times_six(&beside, &triangles) > 0.0);
        assert_eq!(
            inverted_free_shell(&beside, &triangles),
            ShellCheck::Inverted(4)
        );
        assert_eq!(
            inverted_free_shell(&beside, &tetrahedron()),
            ShellCheck::Sound
        );
    }

    /// Cubes from `low` to `low + side`, wound outwards or, when `inward`, inwards.
    fn cubes(cubes: &[([f64; 3], f64, bool)]) -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
        let faces = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let (mut vertices, mut triangles) = (Vec::new(), Vec::new());
        for &(low, side, inward) in cubes {
            let first = numbered(vertices.len());
            vertices.extend((0..8).map(|corner: u32| {
                std::array::from_fn(|axis| low[axis] + f64::from(corner >> axis & 1) * side)
            }));
            triangles.extend(faces.iter().flat_map(|&[a, b, c, d]| {
                [[a, b, c], [a, c, d]].map(|triangle| {
                    let [a, b, c] = triangle.map(|corner| corner + first);
                    if inward { [a, c, b] } else { [a, b, c] }
                })
            }));
        }
        (vertices, triangles)
    }

    /// Review 2026-12-02 R1202ac-STL-1302 follow-up: a captive ball turned inside out in
    /// the cavity of a hollow block lies in other shells but in no material, so it is
    /// refused; wound outwards it is a solid, and a cavity in it lies in its material.
    #[test]
    fn an_inverted_shell_in_a_cavity_lies_in_no_material_and_is_refused() {
        let block = ([0.0; 3], 30.0, false);
        let cavity = ([5.0; 3], 20.0, true);
        let (vertices, triangles) = cubes(&[block, cavity, ([10.0; 3], 10.0, true)]);
        assert!(signed_volume_times_six(&vertices, &triangles) > 0.0);
        assert_eq!(
            inverted_free_shell(&vertices, &triangles),
            ShellCheck::Inverted(24)
        );
        let ball = ([10.0; 3], 10.0, false);
        let (vertices, triangles) = cubes(&[block, cavity, ball]);
        assert_eq!(
            inverted_free_shell(&vertices, &triangles),
            ShellCheck::Sound
        );
        let (vertices, triangles) = cubes(&[block, cavity, ball, ([12.0; 3], 6.0, true)]);
        assert_eq!(
            inverted_free_shell(&vertices, &triangles),
            ShellCheck::Sound
        );
    }

    /// Telling where shells wound inwards lie is bounded: a block holding as many cavities
    /// as it takes to pass the work is refused, not checked for minutes.
    #[test]
    fn telling_where_many_inverted_shells_lie_is_bounded() {
        let cavities = (MAX_SHELL_WORK as f64).sqrt() as usize + 2;
        let mut vertices = vec![
            [0.0, 0.0, 0.0],
            [1e6, 0.0, 0.0],
            [0.0, 1e6, 0.0],
            [0.0, 0.0, 1e6],
        ];
        let mut triangles = tetrahedron();
        for cavity in 0..cavities {
            let at = [1.0 + cavity as f64 * 2.0, 1.0, 1.0];
            let first = numbered(vertices.len());
            vertices.extend([
                at,
                [at[0] + 1.0, at[1], at[2]],
                [at[0], at[1] + 1.0, at[2]],
                [at[0], at[1], at[2] + 1.0],
            ]);
            triangles.extend(
                tetrahedron()
                    .into_iter()
                    .map(|[a, b, c]| [a + first, c + first, b + first]),
            );
        }
        assert_eq!(
            inverted_free_shell(&vertices, &triangles),
            ShellCheck::TooManyShells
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
