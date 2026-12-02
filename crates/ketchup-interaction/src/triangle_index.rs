//! The triangles of one placed part, in world space, grouped into a bounding
//! volume tree so a pointer ray tests only the triangles whose boxes it passes
//! through instead of every triangle of the part.

use crate::{Ray, Vec3};
use ketchup_model::tolerance::{PICK_TRIANGLE_BOX_MARGIN_MM, PICK_TRIANGLE_BOX_MARGIN_SHARE};
use std::fmt;

const LEAF_TRIANGLES: usize = 8;

#[derive(Clone, Copy, Debug)]
struct Bounds {
    min: [f64; 3],
    max: [f64; 3],
}

impl Bounds {
    const EMPTY: Self = Self {
        min: [f64::INFINITY; 3],
        max: [f64::NEG_INFINITY; 3],
    };

    fn of_triangle(corners: &[Vec3; 3]) -> Self {
        let mut bounds = Self::EMPTY;
        for corner in corners {
            for (axis, value) in [corner.x, corner.y, corner.z].into_iter().enumerate() {
                bounds.min[axis] = bounds.min[axis].min(value);
                bounds.max[axis] = bounds.max[axis].max(value);
            }
        }
        let extent = (0..3)
            .map(|axis| bounds.max[axis] - bounds.min[axis])
            .fold(0.0, f64::max);
        // Widened so the tree never drops a hit the scan of every triangle reports.
        let margin = extent * PICK_TRIANGLE_BOX_MARGIN_SHARE + PICK_TRIANGLE_BOX_MARGIN_MM;
        Self {
            min: bounds.min.map(|value| value - margin),
            max: bounds.max.map(|value| value + margin),
        }
    }

    fn is_finite(&self) -> bool {
        self.min
            .iter()
            .chain(&self.max)
            .all(|value| value.is_finite())
    }

    fn union(self, other: Self) -> Self {
        Self {
            min: [0, 1, 2].map(|axis| self.min[axis].min(other.min[axis])),
            max: [0, 1, 2].map(|axis| self.max[axis].max(other.max[axis])),
        }
    }

    fn centroid(&self, axis: usize) -> f64 {
        (self.min[axis] + self.max[axis]) * 0.5
    }

    /// Whether the ray's half-line meets the box. Unlike the part-level box
    /// test it treats only an exactly zero direction component as parallel,
    /// so a nearly parallel ray that drifts into the box is still kept.
    /// `margin_mm` widens the box on every side.
    fn meets(&self, ray: Ray, margin_mm: f64) -> bool {
        let origin = [ray.origin.x, ray.origin.y, ray.origin.z];
        let direction = [ray.direction.x, ray.direction.y, ray.direction.z];
        let min = self.min.map(|value| value - margin_mm);
        let max = self.max.map(|value| value + margin_mm);
        let mut near = f64::NEG_INFINITY;
        let mut far = f64::INFINITY;
        for axis in 0..3 {
            if direction[axis] == 0.0 {
                if origin[axis] < min[axis] || origin[axis] > max[axis] {
                    return false;
                }
                continue;
            }
            let first = (min[axis] - origin[axis]) / direction[axis];
            let second = (max[axis] - origin[axis]) / direction[axis];
            near = near.max(first.min(second));
            far = far.min(first.max(second));
            if far < near {
                return false;
            }
        }
        far >= 0.0
    }
}

/// A tree node. A leaf (`count > 0`) holds `order[first..first + count]`; a
/// branch (`count == 0`) has its left child right after it and its right
/// child at `first`.
#[derive(Clone, Copy, Debug)]
struct Node {
    bounds: Bounds,
    first: usize,
    count: usize,
}

#[derive(Clone, Copy)]
struct Item {
    triangle: usize,
    bounds: Bounds,
}

#[derive(Clone)]
pub(crate) struct TriangleIndex {
    nodes: Vec<Node>,
    order: Vec<usize>,
    /// Triangles with a non-finite corner have no usable box; they are always
    /// handed to the exact triangle test so it decides as it does today.
    unbounded: Vec<usize>,
}

impl fmt::Debug for TriangleIndex {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TriangleIndex")
            .field("nodes", &self.nodes.len())
            .field("triangles", &(self.order.len() + self.unbounded.len()))
            .finish()
    }
}

impl TriangleIndex {
    pub(crate) fn build(triangles: impl IntoIterator<Item = [Vec3; 3]>) -> Self {
        let mut items = Vec::new();
        let mut unbounded = Vec::new();
        for (triangle, corners) in triangles.into_iter().enumerate() {
            // `f64::min`/`max` skip NaN, so a NaN corner must be caught on the
            // corners themselves, not on the box built from them.
            let corners_finite = corners
                .iter()
                .all(|corner| corner.x.is_finite() && corner.y.is_finite() && corner.z.is_finite());
            let bounds = Bounds::of_triangle(&corners);
            if corners_finite && bounds.is_finite() {
                items.push(Item { triangle, bounds });
            } else {
                unbounded.push(triangle);
            }
        }
        let mut nodes = Vec::with_capacity(items.len() / LEAF_TRIANGLES * 2 + 1);
        if !items.is_empty() {
            build_node(&mut nodes, &mut items, 0);
        }
        Self {
            nodes,
            order: items.into_iter().map(|item| item.triangle).collect(),
            unbounded,
        }
    }

    /// Every triangle the ray might hit, in ascending triangle order.
    pub(crate) fn candidates(&self, ray: Ray) -> Vec<usize> {
        self.candidates_within(ray, 0.0)
    }

    /// Every triangle the ray might pass within `tolerance_mm` of, in
    /// ascending triangle order.
    pub(crate) fn candidates_within(&self, ray: Ray, tolerance_mm: f64) -> Vec<usize> {
        let mut candidates = self.unbounded.clone();
        let mut pending = Vec::new();
        if !self.nodes.is_empty() {
            pending.push(0);
        }
        while let Some(index) = pending.pop() {
            let node = self.nodes[index];
            if !node.bounds.meets(ray, tolerance_mm) {
                continue;
            }
            if node.count > 0 {
                candidates.extend_from_slice(&self.order[node.first..node.first + node.count]);
            } else {
                pending.push(node.first);
                pending.push(index + 1);
            }
        }
        candidates.sort_unstable();
        candidates
    }
}

fn build_node(nodes: &mut Vec<Node>, items: &mut [Item], first: usize) {
    let bounds = items
        .iter()
        .fold(Bounds::EMPTY, |bounds, item| bounds.union(item.bounds));
    let index = nodes.len();
    nodes.push(Node {
        bounds,
        first,
        count: items.len(),
    });
    if items.len() <= LEAF_TRIANGLES {
        return;
    }
    let spread = (0..3).map(|axis| {
        let (low, high) =
            items
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), item| {
                    let centroid = item.bounds.centroid(axis);
                    (low.min(centroid), high.max(centroid))
                });
        high - low
    });
    let (axis, widest) = spread.enumerate().fold((0, 0.0), |best, (axis, spread)| {
        if spread > best.1 {
            (axis, spread)
        } else {
            best
        }
    });
    if widest <= 0.0 {
        return;
    }
    let middle = items.len() / 2;
    items.select_nth_unstable_by(middle, |left, right| {
        left.bounds
            .centroid(axis)
            .total_cmp(&right.bounds.centroid(axis))
    });
    let (left, right) = items.split_at_mut(middle);
    build_node(nodes, left, first);
    let right_index = nodes.len();
    build_node(nodes, right, first + middle);
    nodes[index].first = right_index;
    nodes[index].count = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat 100 x 100 grid of unit squares, two triangles each.
    fn grid() -> Vec<[Vec3; 3]> {
        let mut triangles = Vec::new();
        for row in 0..100 {
            for column in 0..100 {
                let (x, y) = (f64::from(column), f64::from(row));
                let corner = |dx: f64, dy: f64| Vec3::new(x + dx, y + dy, 0.0);
                triangles.push([corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0)]);
                triangles.push([corner(0.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0)]);
            }
        }
        triangles
    }

    #[test]
    fn a_ray_down_onto_a_grid_tests_only_the_triangles_around_it() {
        let index = TriangleIndex::build(grid());
        let ray = Ray::new(Vec3::new(37.25, 61.5, 10.0), Vec3::new(0.0, 0.0, -1.0)).unwrap();
        let candidates = index.candidates(ray);
        assert!(candidates.contains(&(2 * (61 * 100 + 37) + 1)));
        assert!(candidates.len() <= 2 * LEAF_TRIANGLES, "{candidates:?}");
    }

    #[test]
    fn a_ray_missing_the_grid_tests_nothing_and_a_broken_triangle_is_always_tested() {
        let mut triangles = grid();
        triangles.push([
            Vec3::new(f64::NAN, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ]);
        let index = TriangleIndex::build(triangles);
        let ray = Ray::new(Vec3::new(-5.0, -5.0, 10.0), Vec3::new(0.0, 0.0, 1.0)).unwrap();
        assert_eq!(index.candidates(ray), vec![20_000]);
    }
}
