//! Where the lines and arcs of a drawing lie that its dimensions measure. A drawing keeps no
//! link between the two: a dimension measures what its points lie on.

use super::UnderlayLines;
use super::edits::UnderlayEdits;
use super::object_query::ObjectIndex;
use super::rehatch::{along_side, same};
use super::trim::{Arc, arcs_of};
use crate::tolerance::{COORDINATE_ROUNDING, DEFAULT_LINEAR_TOLERANCE_MM, same_coordinate_mm};

/// The kinds of object a dimension measures nothing of, with all they place.
const NOT_MEASURED_KINDS: [&str; 4] = ["HATCH", "MPOLYGON", "DIMENSION", "LEADER"];

/// The step from the vertex along an arm of an angle to where a line along the arm is looked
/// for, as a share of the arm.
const ARM_STEP: f64 = 1.0 / 1000.0;

/// What is drawn: the straight pieces of lines, and of the chords an arc is drawn by, and the
/// arcs and circles.
#[derive(Default)]
pub(super) struct Drawn {
    pub(super) sides: Vec<[[f64; 2]; 2]>,
    pub(super) arcs: Vec<Arc>,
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
        self.arcs.extend(arcs_of(index, lines, edits, id));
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

    /// Hands `visit` the number of each point on the circle of `arc` or in its centre, where
    /// there it is, and its place.
    pub(super) fn on_circle(&self, arc: &Arc, mut visit: impl FnMut(usize, OnCircle, [f64; 2])) {
        let corner = |side: f64| arc.c.map(|value| value + side * arc.r);
        self.near([corner(-1.0), corner(1.0)], |number, point| {
            let way = [point[0] - arc.c[0], point[1] - arc.c[1]];
            let away = way[0].hypot(way[1]);
            let out = |of: f64| arc.c.map(|value| value + of);
            if away > 0.0 && same(out(away), out(arc.r)) {
                let on = if arc.ends().iter().any(|end| same(*end, point)) {
                    OnCircle::End
                } else if arc.reaches(point) {
                    OnCircle::Arc
                } else {
                    OnCircle::Past
                };
                visit(number, on, point);
            } else if same(point, arc.c) {
                visit(number, OnCircle::Center, point);
            }
        });
    }
}

/// Where a point lies on the circle of an arc.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum OnCircle {
    /// Where the arc begins or ends.
    End,
    /// On the arc between its ends, or on a whole circle.
    Arc,
    /// On the part of the circle past the ends of the arc, where nothing is drawn.
    Past,
    Center,
}

/// A place a dimension measures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    pub(super) at_mm: [f64; 2],
    /// The centre of the circle a radius or diameter there is of: its point may lie past the
    /// ends of an arc about it.
    pub(super) about_mm: Option<[f64; 2]>,
}

impl Place {
    pub(super) const fn new(at_mm: [f64; 2]) -> Self {
        Self {
            at_mm,
            about_mm: None,
        }
    }
}

/// What of an object holds a place.
#[derive(Clone, Copy, Debug)]
pub(super) struct Hold {
    /// The object, or the one at the top of the drawing that placed it.
    pub(super) object: u32,
    /// Whether the place is a corner or an end of it.
    pub(super) corner: bool,
    /// Whether a straight piece that runs level holds it.
    pub(super) level: bool,
}

/// Hands `visit` the number of each of `places` that lies on something of `lines`, drawn with
/// `edits`, that a dimension measures: on a line, on an arc or in its centre; and what holds
/// it there. Layers that are not shown and blocks hold a place too.
pub(super) fn held_by(
    places: &[Place],
    index: &ObjectIndex<'_>,
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
    mut visit: impl FnMut(usize, Hold),
) {
    if places.is_empty() {
        return;
    }
    let sorted = Points::new(places.iter().map(|place| place.at_mm));
    for (id, measured) in (0_u32..).zip(measured(lines)) {
        if !measured {
            continue;
        }
        let arcs = arcs_of(index, lines, edits, id);
        let mut hold = |number, corner, level| {
            let object = index.top_level_of(id);
            let hold = Hold {
                object,
                corner,
                level,
            };
            visit(number, hold);
        };
        for run in index.own_polylines(id) {
            for pair in run.windows(2) {
                let side = [pair[0], pair[1]];
                sorted.near(side, |number, point| {
                    if along_side(side, point).is_some() {
                        // An arc is drawn by chords, whose corners are none of its own.
                        let corner = side.iter().any(|end| same(*end, point))
                            && !arcs.iter().any(|arc| arc.passes(point));
                        let level = arcs.is_empty() && same_coordinate_mm(side[0][1], side[1][1]);
                        hold(number, corner, level);
                    }
                });
            }
        }
        for arc in &arcs {
            sorted.on_circle(arc, |number, on, _| {
                let its_own = |about: [f64; 2]| same(about, arc.c);
                if on != OnCircle::Past || places[number].about_mm.is_some_and(its_own) {
                    hold(number, on == OnCircle::End, false);
                }
            });
        }
    }
}

/// Whether each of `places` lies on something, as [`held_by`] finds it.
pub(super) fn lie_on(
    places: &[Place],
    index: &ObjectIndex<'_>,
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
) -> Vec<bool> {
    let mut held = vec![false; places.len()];
    held_by(places, index, lines, edits, |number, _| held[number] = true);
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
