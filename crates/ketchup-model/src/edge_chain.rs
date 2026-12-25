//! How edges hang together by their ends: which ends are one joint, and the way along the
//! edges from one joint to another. Only the ends count here, so lines, arcs and the pieces
//! of a path are all the same to it; what a way may use is up to the caller.
use ketchup_geometry::linalg::Vec3;
use std::collections::VecDeque;

/// Edges joined where their ends meet. An edge is named by its place in the list the net was
/// made of, a joint by its place among the joints.
pub struct EdgeNet {
    joints: Vec<Vec3>,
    ends: Vec<[usize; 2]>,
    /// The edges that end at each joint.
    at: Vec<Vec<usize>>,
}

/// One edge of a way, gone along from its first end to its second or `reversed`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChainStep {
    pub edge: usize,
    pub reversed: bool,
}

impl EdgeNet {
    /// Joins the ends no farther than `touch_mm` from one another. A joint is at the end of
    /// the first edge that ends there.
    #[must_use]
    pub fn new(edges: &[[Vec3; 2]], touch_mm: f64) -> Self {
        let points = edges.as_flattened();
        let mut along_x = (0..points.len()).collect::<Vec<_>>();
        along_x.sort_by(|a, b| points[*a].x.total_cmp(&points[*b].x));
        let mut place = vec![0; points.len()];
        for (index, end) in along_x.iter().enumerate() {
            place[*end] = index;
        }
        let mut joint_of = vec![None; points.len()];
        let mut joints = Vec::new();
        for (end, point) in points.iter().enumerate() {
            if joint_of[end].is_some() {
                continue;
            }
            let near = |other: &&usize| (points[**other].x - point.x).abs() <= touch_mm;
            let before = (along_x[..place[end]].iter().rev()).take_while(near);
            let after = along_x[place[end] + 1..].iter().take_while(near);
            for other in before.chain(after) {
                if joint_of[*other].is_none() && points[*other].distance(*point) <= touch_mm {
                    joint_of[*other] = Some(joints.len());
                }
            }
            joint_of[end] = Some(joints.len());
            joints.push(*point);
        }
        // Every end has its joint by now.
        let joint_of = joint_of.into_iter().flatten().collect::<Vec<_>>();
        let ends = (joint_of.chunks_exact(2))
            .map(|pair| [pair[0], pair[1]])
            .collect::<Vec<_>>();
        let mut at = vec![Vec::new(); joints.len()];
        for (edge, [first, second]) in ends.iter().enumerate() {
            at[*first].push(edge);
            if first != second {
                at[*second].push(edge);
            }
        }
        Self { joints, ends, at }
    }

    /// The joints `edge` begins and ends at.
    #[must_use]
    pub fn ends_of(&self, edge: usize) -> [usize; 2] {
        self.ends[edge]
    }

    /// Where `joint` is.
    #[must_use]
    pub fn point(&self, joint: usize) -> Vec3 {
        self.joints[joint]
    }

    /// The edges that end at `joint`.
    #[must_use]
    pub fn edges_at(&self, joint: usize) -> &[usize] {
        &self.at[joint]
    }

    /// The way with the fewest edges from the joint `from` to the joint `to` over the edges
    /// `usable` accepts; it passes no joint twice.
    #[must_use]
    pub fn shortest_way(
        &self,
        from: usize,
        to: usize,
        usable: impl Fn(usize) -> bool,
    ) -> Option<Vec<ChainStep>> {
        // The step each joint was first reached by, and the joint it came from.
        let mut reached: Vec<Option<(usize, ChainStep)>> = vec![None; self.joints.len()];
        let mut next = VecDeque::from([from]);
        while let Some(joint) = next.pop_front() {
            if joint == to {
                break;
            }
            for &edge in self.edges_at(joint) {
                let [first, second] = self.ends[edge];
                let reversed = first != joint;
                let other = if reversed { first } else { second };
                if other != from && reached[other].is_none() && usable(edge) {
                    reached[other] = Some((joint, ChainStep { edge, reversed }));
                    next.push_back(other);
                }
            }
        }
        let mut way = Vec::new();
        let mut joint = to;
        while joint != from {
            let (before, step) = reached[joint]?;
            way.push(step);
            joint = before;
        }
        way.reverse();
        Some(way)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64) -> Vec3 {
        Vec3::new(x, y, 0.0)
    }

    fn step(edge: usize, reversed: bool) -> ChainStep {
        ChainStep { edge, reversed }
    }

    #[test]
    fn a_way_goes_over_edges_drawn_in_any_order_and_direction() {
        let net = EdgeNet::new(
            &[
                [at(0.0, 0.0), at(10.0, 0.0)],
                [at(0.0, 10.0), at(0.0, 0.0)],
                [at(10.0, 10.0), at(10.0, 0.0)],
                [at(10.0, 10.0), at(0.0, 10.0)],
            ],
            0.01,
        );
        let [start, end] = net.ends_of(0);
        let others = |edge| edge != 0;
        assert_eq!(
            net.shortest_way(end, start, others),
            Some(vec![step(2, true), step(3, false), step(1, false)])
        );
        assert_eq!(net.shortest_way(end, start, |edge| edge > 1), None);
        assert_eq!(net.shortest_way(start, start, others), Some(vec![]));
        assert_eq!(net.point(end), at(10.0, 0.0));
    }

    #[test]
    fn of_two_ways_the_one_with_fewer_edges_is_taken() {
        let net = EdgeNet::new(
            &[
                [at(0.0, 0.0), at(5.0, 8.0)],
                [at(5.0, 8.0), at(10.0, 0.0)],
                [at(0.0, 0.0), at(4.0, 0.0)],
                [at(4.0, 0.0), at(7.0, 0.0)],
                [at(7.0, 0.0), at(10.0, 0.0)],
                // Back where it began: no way uses it.
                [at(4.0, 0.0), at(4.0, 0.0)],
            ],
            0.01,
        );
        let [from, to] = [net.ends_of(0)[0], net.ends_of(4)[1]];
        assert_eq!(
            net.shortest_way(from, to, |_| true),
            Some(vec![step(0, false), step(1, false)])
        );
        assert_eq!(
            net.shortest_way(from, to, |edge| edge > 1)
                .map(|way| way.len()),
            Some(3)
        );
        assert_eq!(net.edges_at(net.ends_of(3)[0]), [2, 3, 5]);
    }

    #[test]
    fn ends_apart_by_less_than_the_touch_are_one_joint_at_the_first_of_them() {
        let net = EdgeNet::new(
            &[
                [at(0.0, 0.0), at(10.0, 0.0)],
                [at(9.995, 0.0), at(10.0, 5.0)],
                [at(10.0, 0.02), at(10.005, 5.0)],
            ],
            0.01,
        );
        assert_eq!(net.ends_of(1)[0], net.ends_of(0)[1]);
        assert_ne!(net.ends_of(2)[0], net.ends_of(0)[1]);
        assert_eq!(net.ends_of(2)[1], net.ends_of(1)[1]);
        assert_eq!(net.point(net.ends_of(1)[0]), at(10.0, 0.0));
    }
}
