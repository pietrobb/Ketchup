//! Where the lines and arcs of a drawing lie that its dimensions measure. A drawing keeps no
//! link between the two: a dimension measures what its points lie on.

use super::UnderlayLines;
use super::edits::UnderlayEdits;
use super::object_query::ObjectIndex;
use super::rehatch::{along_side, same};
use super::trim::circles_of;
use crate::tolerance::{COORDINATE_ROUNDING, DEFAULT_LINEAR_TOLERANCE_MM};

/// The kinds of object a dimension measures nothing of, with all they place.
const NOT_MEASURED_KINDS: [&str; 4] = ["HATCH", "MPOLYGON", "DIMENSION", "LEADER"];

/// The step from the vertex along an arm of an angle to where a line along the arm is looked
/// for, as a share of the arm.
const ARM_STEP: f64 = 1.0 / 1000.0;

/// What is drawn: the straight pieces of lines, and of the chords an arc is drawn by, and the
/// circles arcs lie on, each its centre and radius.
#[derive(Default)]
pub(super) struct Drawn {
    pub(super) sides: Vec<[[f64; 2]; 2]>,
    pub(super) circles: Vec<([f64; 2], f64)>,
}

impl Drawn {
    /// What object `id` of `lines`, drawn with `edits`, draws itself.
    fn add(
        &mut self,
        index: &ObjectIndex<'_>,
        lines: &UnderlayLines,
        edits: &UnderlayEdits,
        id: u32,
    ) {
        for run in index.own_polylines(id) {
            self.sides
                .extend(run.windows(2).map(|pair| [pair[0], pair[1]]));
        }
        self.circles.extend(circles_of(index, lines, edits, id));
    }

    /// What of `ids` of `lines`, drawn with `edits`, and of all they place can be measured.
    pub(super) fn of(
        index: &ObjectIndex<'_>,
        lines: &UnderlayLines,
        edits: &UnderlayEdits,
        ids: impl IntoIterator<Item = u32>,
    ) -> Self {
        let measured = measured(lines);
        let mut drawn = Self::default();
        for id in ids.into_iter().flat_map(|id| index.below(id)) {
            if measured.get(super::index(id)) == Some(&true) {
                drawn.add(index, lines, edits, id);
            }
        }
        drawn
    }
}

/// Which objects of `lines` a dimension can measure.
fn measured(lines: &UnderlayLines) -> Vec<bool> {
    lines
        .with_children(|id| {
            (lines.objects().objects.get(super::index(id)))
                .is_some_and(|object| NOT_MEASURED_KINDS.contains(&object.kind.name()))
        })
        .into_iter()
        .map(|not| !not)
        .collect()
}

/// Points sorted along X, each with its number, so a line is asked only about those near it.
pub(super) struct Points(Vec<([f64; 2], usize)>);

impl Points {
    pub(super) fn new(points: impl IntoIterator<Item = [f64; 2]>) -> Self {
        let mut points = (points.into_iter().enumerate())
            .map(|(number, point)| (point, number))
            .collect::<Vec<_>>();
        points.sort_by(|(a, _), (b, _)| a[0].total_cmp(&b[0]));
        Self(points)
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    /// Hands `visit` the number and place of each point in the box around `a` and `b`.
    pub(super) fn near(&self, [a, b]: [[f64; 2]; 2], mut visit: impl FnMut(usize, [f64; 2])) {
        let slack = |value: f64| DEFAULT_LINEAR_TOLERANCE_MM + COORDINATE_ROUNDING * value.abs();
        let low = [0, 1].map(|axis| a[axis].min(b[axis]));
        let high = [0, 1].map(|axis| a[axis].max(b[axis]));
        let low = low.map(|value| value - 2.0 * slack(value));
        let high = high.map(|value| value + 2.0 * slack(value));
        let first = self.0.partition_point(|(point, _)| point[0] < low[0]);
        for (point, number) in &self.0[first..] {
            if point[0] > high[0] {
                break;
            }
            if (low[1]..=high[1]).contains(&point[1]) {
                visit(*number, *point);
            }
        }
    }

    /// Hands `visit` the number of each point on the circle about `center` or in its centre,
    /// whether it is on the circle, and its place.
    pub(super) fn on_circle(
        &self,
        (center, radius): ([f64; 2], f64),
        mut visit: impl FnMut(usize, bool, [f64; 2]),
    ) {
        let corner = |side: f64| center.map(|value| value + side * radius);
        self.near([corner(-1.0), corner(1.0)], |number, point| {
            let way = [point[0] - center[0], point[1] - center[1]];
            let away = way[0].hypot(way[1]);
            let out = |of: f64| center.map(|value| value + of);
            if away > 0.0 && same(out(away), out(radius)) {
                visit(number, true, point);
            } else if same(point, center) {
                visit(number, false, point);
            }
        });
    }
}

/// Whether each of `points` lies on something of `lines`, drawn with `edits`, that a
/// dimension measures: on a line, on the circle of an arc or in its centre. Layers that are
/// not shown and blocks hold a point too.
pub(super) fn lie_on(
    points: &[[f64; 2]],
    index: &ObjectIndex<'_>,
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
) -> Vec<bool> {
    let mut held = vec![false; points.len()];
    let sorted = Points::new(points.iter().copied());
    for (id, measured) in (0_u32..).zip(measured(lines)) {
        if points.is_empty() {
            break;
        }
        if !measured {
            continue;
        }
        for run in index.own_polylines(id) {
            for pair in run.windows(2) {
                let side = [pair[0], pair[1]];
                sorted.near(side, |number, point| {
                    held[number] |= along_side(side, point).is_some();
                });
            }
        }
        for circle in circles_of(index, lines, edits, id) {
            sorted.on_circle(circle, |number, _, _| held[number] = true);
        }
    }
    held
}

/// The points beside `vertex` where a line along the arm from there to `arm` runs, on either
/// side of the vertex.
pub(super) fn beside_vertex(vertex: [f64; 2], arm: [f64; 2]) -> [[f64; 2]; 2] {
    [ARM_STEP, -ARM_STEP]
        .map(|share| [0, 1].map(|axis| vertex[axis] + share * (arm[axis] - vertex[axis])))
}

/// `arm`, a point on an arm of an angle, turned half round about its vertex: a line may lie
/// on the other side of it.
pub(super) fn across_vertex(vertex: [f64; 2], arm: [f64; 2]) -> [f64; 2] {
    [0, 1].map(|axis| 2.0 * vertex[axis] - arm[axis])
}
