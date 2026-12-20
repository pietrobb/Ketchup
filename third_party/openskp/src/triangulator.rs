//! Face normals and planar-face triangulation (`triangulator.hpp` /
//! `triangulator.cpp`).

use std::collections::BTreeMap;

use crate::earcut::{earcut_2d, EarPoint};
use crate::model::{EntityId, Vec3, Vertex};

/// Newell's-method unit normal of a polygon, or `None` for fewer than three
/// points or a degenerate (zero-area) polygon.
pub fn compute_face_normal(points: &[Vec3]) -> Option<Vec3> {
    if points.len() < 3 {
        return None;
    }
    let mut normal = [0.0; 3];
    for i in 0..points.len() {
        let current = &points[i];
        let next = &points[(i + 1) % points.len()];
        normal[0] += (current[1] - next[1]) * (current[2] + next[2]);
        normal[1] += (current[2] - next[2]) * (current[0] + next[0]);
        normal[2] += (current[0] - next[0]) * (current[1] + next[1]);
    }
    let length = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    if !length.is_finite() || length < 1e-12 {
        return None;
    }
    for value in &mut normal {
        *value /= length;
    }
    Some(normal)
}

/// Triangulates a planar face given as vertex-id loops (`loops[0]` the outer
/// boundary, the rest holes) in the plane of `normal`. Returns vertex-id
/// triples; empty when a general-path loop references a vertex missing from
/// `vertices`.
pub fn triangulate_face_3d(
    vertices: &BTreeMap<EntityId, Vertex>,
    loops: &[Vec<EntityId>],
    normal: Vec3,
) -> Vec<[EntityId; 3]> {
    triangulate_with(
        |id| vertices.get(&id).map(|q| [q.x, q.y, q.z]),
        loops,
        normal,
    )
}

/// Whether to split the quad along its 0-2 diagonal. A concave quad whose
/// reflex corner is 1 or 3 has that diagonal outside it: triangles (0,1,2) and
/// (0,2,3) then turn opposite ways and cover more than the face, and the 1-3
/// split covers exactly the face. A self-intersecting or warped quad can fail
/// the turn test with the 1-3 split no better, so 1-3 is taken only when it
/// covers less area.
fn split_quad_along_02(lookup: &impl Fn(EntityId) -> Option<Vec3>, quad: &[EntityId]) -> bool {
    let mut p = [[0.0; 3]; 4];
    for (slot, &id) in p.iter_mut().zip(quad) {
        match lookup(id) {
            Some(v) => *slot = v,
            None => return true,
        }
    }
    // Twice the area vector of triangle (a, b, c).
    let area2 = |a: usize, b: usize, c: usize| {
        let u = [p[b][0] - p[a][0], p[b][1] - p[a][1], p[b][2] - p[a][2]];
        let v = [p[c][0] - p[a][0], p[c][1] - p[a][1], p[c][2] - p[a][2]];
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let dot = |a: Vec3, b: Vec3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (t012, t023) = (area2(0, 1, 2), area2(0, 2, 3));
    if dot(t012, t023) >= 0.0 {
        return true;
    }
    let (t123, t130) = (area2(1, 2, 3), area2(1, 3, 0));
    dot(t123, t123).sqrt() + dot(t130, t130).sqrt()
        >= dot(t012, t012).sqrt() + dot(t023, t023).sqrt()
}

/// [`triangulate_face_3d`] over any vertex lookup (the scene builders read the
/// builder's own `id -> position` map instead of copying it into `Vertex`es).
pub(crate) fn triangulate_with(
    lookup: impl Fn(EntityId) -> Option<Vec3>,
    loops: &[Vec<EntityId>],
    n: Vec3,
) -> Vec<[EntityId; 3]> {
    let triangles = triangulate_unrepaired(&lookup, loops, n);
    repair_t_junctions(&lookup, loops, triangles)
}

/// Makes the triangles meet every corner of the face's loops. Earcut and the
/// quad split leave a triangle of zero area at a corner that lies on the
/// straight line between its neighbours, and earcut drops such a corner
/// altogether when holes lie side by side on one line; either way a triangle side then runs past a corner that the
/// neighbouring face does use, and the shell is no longer closed there. Zero-area
/// triangles are removed and each triangle whose side passes through a corner is
/// split at it, so the face covers the same area and meets each of its edges
/// once. A clean triangulation, where every loop edge is a triangle side, is
/// returned as it is.
fn repair_t_junctions(
    lookup: &impl Fn(EntityId) -> Option<Vec3>,
    loops: &[Vec<EntityId>],
    mut triangles: Vec<[EntityId; 3]>,
) -> Vec<[EntityId; 3]> {
    let point = |id: EntityId| lookup(id).unwrap_or([f64::NAN; 3]);
    let sub = |a: Vec3, b: Vec3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: Vec3, b: Vec3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |u: Vec3, v: Vec3| {
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let mut extent = 0.0_f64;
    for corner in loops.iter().flatten() {
        for value in point(*corner) {
            extent = extent.max(value.abs());
        }
    }
    let tolerance = extent.max(1.0) * 1e-9;
    // Whether `m` lies on the side `a-b`, strictly between its ends.
    let on_side = |a: EntityId, b: EntityId, m: EntityId| {
        let (pa, pb, pm) = (point(a), point(b), point(m));
        let side = sub(pb, pa);
        let length2 = dot(side, side);
        let along = dot(sub(pm, pa), side);
        let twice_area = cross(side, sub(pm, pa));
        let height = dot(twice_area, twice_area).sqrt();
        length2 > tolerance * tolerance
            && along > tolerance * length2.sqrt()
            && along < length2 - tolerance * length2.sqrt()
            && height <= tolerance * length2.sqrt()
    };
    let zero_area = |t: &[EntityId; 3]| {
        let [a, b, c] = t.map(point);
        let doubled = cross(sub(b, a), sub(c, a));
        let longest = [sub(b, a), sub(c, b), sub(a, c)]
            .iter()
            .map(|side| dot(*side, *side).sqrt())
            .fold(0.0, f64::max);
        dot(doubled, doubled).sqrt() <= tolerance * longest
    };
    let mut known = std::collections::HashSet::new();
    for t in &triangles {
        for i in 0..3 {
            known.insert((t[i], t[(i + 1) % 3]));
        }
    }
    // The corners of zero-area triangles and of loop edges the triangles lack: the only
    // ones a side can run past.
    let mut suspects: Vec<EntityId> = triangles
        .iter()
        .filter(|t| zero_area(t))
        .flatten()
        .copied()
        .collect();
    for lp in loops {
        for (i, &from) in lp.iter().enumerate() {
            let to = lp[(i + 1) % lp.len()];
            if !known.contains(&(from, to)) && !known.contains(&(to, from)) {
                suspects.extend([from, to]);
            }
        }
    }
    if suspects.is_empty() {
        return triangles;
    }
    suspects.sort_unstable();
    suspects.dedup();
    triangles.retain(|t| !zero_area(t));
    let mut budget = (triangles.len() + suspects.len()) * 4;
    while budget > 0 {
        budget -= 1;
        let split = triangles.iter().enumerate().find_map(|(index, t)| {
            (0..3).find_map(|i| {
                let (a, b) = (t[i], t[(i + 1) % 3]);
                suspects
                    .iter()
                    .find(|&&m| m != a && m != b && on_side(a, b, m))
                    .map(|&m| (index, i, m))
            })
        });
        let Some((index, i, m)) = split else {
            break;
        };
        let t = triangles[index];
        let (a, b, d) = (t[i], t[(i + 1) % 3], t[(i + 2) % 3]);
        triangles[index] = [a, m, d];
        triangles.push([m, b, d]);
    }
    triangles
}

fn triangulate_unrepaired(
    lookup: &impl Fn(EntityId) -> Option<Vec3>,
    loops: &[Vec<EntityId>],
    mut n: Vec3,
) -> Vec<[EntityId; 3]> {
    if loops.is_empty() {
        return Vec::new();
    }
    if loops.len() == 1 && loops[0].len() == 3 {
        return vec![[loops[0][0], loops[0][1], loops[0][2]]];
    }
    if loops.len() == 1 && loops[0].len() == 4 {
        let q = &loops[0];
        if split_quad_along_02(&lookup, q) {
            return vec![[q[0], q[1], q[2]], [q[0], q[2], q[3]]];
        }
        return vec![[q[1], q[2], q[3]], [q[1], q[3], q[0]]];
    }
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if !len.is_finite() || len < 1e-6 {
        n = [0.0, 0.0, 1.0];
    } else {
        for x in &mut n {
            *x /= len;
        }
    }
    let seed: Vec3 = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let mut u = [
        n[1] * seed[2] - n[2] * seed[1],
        n[2] * seed[0] - n[0] * seed[2],
        n[0] * seed[1] - n[1] * seed[0],
    ];
    let len = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
    if len < 1e-12 {
        u = [1.0, 0.0, 0.0];
    } else {
        for x in &mut u {
            *x /= len;
        }
    }
    let v = [
        n[1] * u[2] - n[2] * u[1],
        n[2] * u[0] - n[0] * u[2],
        n[0] * u[1] - n[1] * u[0],
    ];
    let mut projected = Vec::with_capacity(loops.len());
    for lp in loops {
        let mut p = Vec::with_capacity(lp.len());
        for &id in lp {
            let Some(q) = lookup(id) else {
                return Vec::new();
            };
            p.push(EarPoint {
                x: q[0] * u[0] + q[1] * u[1] + q[2] * u[2],
                y: q[0] * v[0] + q[1] * v[1] + q[2] * v[2],
                id,
            });
        }
        projected.push(p);
    }
    let triangles = earcut_2d(projected);
    if !triangles.is_empty() {
        return triangles;
    }
    // Fan triangulation fallback for outer loop when earcut yields no triangles
    // (e.g. degenerate or self-touching polygons), matching Python's _core.py.
    let outer = &loops[0];
    if outer.len() < 3 {
        return Vec::new();
    }
    (1..outer.len() - 1)
        .map(|i| [outer[0], outer[i], outer[i + 1]])
        .collect()
}
