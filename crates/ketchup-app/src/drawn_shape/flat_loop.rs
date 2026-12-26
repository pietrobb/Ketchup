//! How two closed outlines in one plane lie to each other.
use super::within_loop;
use ketchup_geometry::linalg::{cross2, point_segment_distance2, sub2};
use ketchup_model::tolerance::PICK_MATCH_MM;

/// Sides looked at together: two round outlines have a million pairs of them.
const CHUNK: usize = 32;

type Side = [[f64; 2]; 2];

/// How another outline lies to one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Relation {
    /// The other lies inside this one.
    Holds,
    /// This one lies inside the other.
    LiesIn,
    Apart,
    /// They touch or cross.
    Meets,
}

/// A closed outline by its corners, curves in steps.
pub(super) struct FlatLoop {
    corners: Vec<[f64; 2]>,
    chunks: Vec<Chunk>,
}

struct Chunk {
    sides: Vec<Side>,
    low: [f64; 2],
    high: [f64; 2],
}

impl Chunk {
    fn new(sides: Vec<Side>) -> Self {
        let points = || sides.iter().flatten();
        let bound = |axis: usize, from: f64, pick: fn(f64, f64) -> f64| {
            points().map(|point| point[axis]).fold(from, pick)
        };
        Self {
            low: [0, 1].map(|axis| bound(axis, f64::INFINITY, f64::min)),
            high: [0, 1].map(|axis| bound(axis, f64::NEG_INFINITY, f64::max)),
            sides,
        }
    }

    fn is_near(&self, other: &Self) -> bool {
        (0..2).all(|axis| {
            self.low[axis] <= other.high[axis] + PICK_MATCH_MM
                && other.low[axis] <= self.high[axis] + PICK_MATCH_MM
        })
    }
}

/// Whether two sides go through each other, their ends clear of the other side's line.
fn cross_over([a, b]: Side, [c, d]: Side) -> bool {
    let apart = |[from, to]: Side, ends: Side| {
        let along = sub2(to, from);
        let length = along[0].hypot(along[1]);
        let [first, second] = ends.map(|end| cross2(along, sub2(end, from)));
        first.abs().min(second.abs()) > PICK_MATCH_MM * length && (first > 0.0) != (second > 0.0)
    };
    apart([a, b], [c, d]) && apart([c, d], [a, b])
}

fn touch([a, b]: Side, [c, d]: Side) -> bool {
    cross_over([a, b], [c, d])
        || [(a, [c, d]), (b, [c, d]), (c, [a, b]), (d, [a, b])]
            .into_iter()
            .any(|(point, [from, to])| point_segment_distance2(point, from, to) <= PICK_MATCH_MM)
}

impl FlatLoop {
    pub(super) fn new(corners: Vec<[f64; 2]>) -> Self {
        let sides = (corners.iter().zip(corners.iter().cycle().skip(1)))
            .map(|(from, to)| [*from, *to])
            .collect::<Vec<_>>();
        Self {
            chunks: (sides.chunks(CHUNK))
                .map(|sides| Chunk::new(sides.to_vec()))
                .collect(),
            corners,
        }
    }

    fn any_sides(&self, other: &Self, found: impl Fn(Side, Side) -> bool) -> bool {
        self.chunks.iter().any(|chunk| {
            (other.chunks.iter())
                .filter(|near| chunk.is_near(near))
                .any(|near| {
                    let of_other = |side: &Side| near.sides.iter().any(|next| found(*side, *next));
                    chunk.sides.iter().any(of_other)
                })
        })
    }

    fn holds(&self, point: Option<&[f64; 2]>) -> bool {
        self.corners.len() >= 3
            && point.is_some_and(|point| within_loop(&self.corners, *point, 0.0))
    }

    pub(super) fn relation(&self, other: &Self) -> Relation {
        if self.any_sides(other, touch) {
            Relation::Meets
        } else if self.holds(other.corners.first()) {
            Relation::Holds
        } else if other.holds(self.corners.first()) {
            Relation::LiesIn
        } else {
            Relation::Apart
        }
    }

    /// Whether all of `other` is inside this one or on it.
    pub(super) fn wraps(&self, other: &Self) -> bool {
        match self.relation(other) {
            Relation::Holds => true,
            Relation::LiesIn | Relation::Apart => false,
            Relation::Meets => {
                !self.crosses(other)
                    && (other.chunks.iter().flat_map(|chunk| chunk.sides.iter())).all(
                        |[from, to]| {
                            let middle = [0, 1].map(|axis| from[axis].midpoint(to[axis]));
                            [*from, middle]
                                .iter()
                                .all(|point| within_loop(&self.corners, *point, PICK_MATCH_MM))
                        },
                    )
            }
        }
    }

    /// Whether the two cross, not only touch.
    pub(super) fn crosses(&self, other: &Self) -> bool {
        self.any_sides(other, cross_over)
    }

    /// Whether some of `other`, which meets this one, is inside it.
    pub(super) fn is_entered_by(&self, other: &Self) -> bool {
        (other.chunks.iter().flat_map(|chunk| chunk.sides.iter())).any(|[from, to]| {
            let middle = [0, 1].map(|axis| from[axis].midpoint(to[axis]));
            [*from, middle].iter().any(|point| {
                self.holds(Some(point))
                    && (self.chunks.iter().flat_map(|chunk| chunk.sides.iter()))
                        .all(|[a, b]| point_segment_distance2(*point, *a, *b) > PICK_MATCH_MM)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn rectangle([x0, y0]: [f64; 2], [x1, y1]: [f64; 2]) -> FlatLoop {
        FlatLoop::new(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
    }

    fn circle(radius: f64) -> FlatLoop {
        let corners = (0..1024).map(|step| {
            let angle = f64::from(step) / 1024.0 * TAU;
            [radius * angle.cos(), radius * angle.sin()]
        });
        FlatLoop::new(corners.collect())
    }

    #[test]
    fn outlines_hold_meet_and_miss_each_other() {
        let square = rectangle([-10.0, -10.0], [10.0, 10.0]);
        for (other, relation, crosses) in [
            (circle(9.0), Relation::Holds, false),
            (circle(20.0), Relation::LiesIn, false),
            (circle(10.0), Relation::Meets, false),
            (circle(12.0), Relation::Meets, true),
            (rectangle([10.0, 0.0], [20.0, 5.0]), Relation::Meets, false),
            (rectangle([-20.0, -5.0], [20.0, 5.0]), Relation::Meets, true),
            (rectangle([11.0, 0.0], [20.0, 5.0]), Relation::Apart, false),
            // Beside it, though the rectangle around both is the same.
            (
                FlatLoop::new(vec![[-9.0, 30.0], [30.0, -9.0], [30.0, 30.0]]),
                Relation::Apart,
                false,
            ),
        ] {
            assert_eq!(square.relation(&other), relation, "{:?}", other.corners[0]);
            assert_eq!(square.crosses(&other), crosses, "{:?}", other.corners[0]);
        }
    }

    #[test]
    fn an_outline_wraps_all_that_lies_in_or_on_it() {
        let square = rectangle([-10.0, -10.0], [10.0, 10.0]);
        for (other, wrapped) in [
            (circle(9.0), true),
            (circle(10.0), true),
            (circle(12.0), false),
            (rectangle([-10.0, -10.0], [10.0, 10.0]), true),
            (rectangle([-10.0, -10.0], [0.0, 0.0]), true),
            (rectangle([-20.0, -10.0], [0.0, 0.0]), false),
            (rectangle([10.0, -10.0], [20.0, 10.0]), false),
            (rectangle([-10.0, -10.0], [20.0, 20.0]), false),
        ] {
            assert_eq!(square.wraps(&other), wrapped, "{:?}", other.corners);
        }
    }

    #[test]
    fn only_an_outline_that_runs_inside_enters_another() {
        let square = rectangle([-10.0, -10.0], [10.0, 10.0]);
        assert!(square.is_entered_by(&rectangle([-10.0, -5.0], [0.0, 5.0])));
        assert!(square.is_entered_by(&rectangle([-20.0, -5.0], [20.0, 5.0])));
        assert!(!square.is_entered_by(&rectangle([10.0, 0.0], [20.0, 5.0])));
        assert!(!square.is_entered_by(&rectangle([-10.0, -10.0], [10.0, 10.0])));
        assert!(!square.is_entered_by(&rectangle([-10.0, -10.0], [20.0, 20.0])));
    }
}
