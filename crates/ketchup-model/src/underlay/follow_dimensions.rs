//! Dimensions, elevation marks and leaders of a drawing go along with the lines they measure
//! (R1223og-AN-G1). Nothing stored says which line a dimension measures, so the edit that
//! moves a line takes the points on it along, in the same batch, as it does the hatch of a
//! closed polyline ([`super::rehatch`]). Where another line that stays has an end in the same
//! place, the dimension still goes with the moved one: that is the one looked at.

use std::collections::BTreeSet;

use ketchup_geometry::linalg::{cross2, dot2, sub2};

use super::angular_dimension::AngularDimension;
use super::dimension::LinearDimension;
use super::dimension_places::{Drawn, Points, across_vertex, beside_vertex, lie_on};
use super::drawn::scale_of;
use super::edits::{UnderlayEdits, UnderlayObjectError};
use super::elevation_mark::ElevationMark;
use super::object_query::ObjectIndex;
use super::objects::{Affine, ObjectDetail, ObjectKind, UnderlayObject, apply};
use super::radial_dimension::{RadialDimension, RadialGrip};
use super::read_dimension::{ReadDimension, redimension};
use super::rehatch::{along_side, at_share, same};
use super::{Underlay, UnderlayLines};
use crate::tolerance::{NEGLIGIBLE, ROUNDING, same_coordinate_mm};

/// Where points of a drawing go in one edit of it.
pub(super) enum Moved<'a> {
    /// The corners of one polyline, or the two ends of a straight line, from where they were
    /// to where they are.
    Corners {
        before: &'a [[f64; 2]],
        after: &'a [[f64; 2]],
        closed: bool,
    },
    /// The ends of an arc turned about its centre.
    Ends {
        before: [[f64; 2]; 2],
        after: [[f64; 2]; 2],
    },
    /// Whole objects `ids` by `map`, a similarity.
    Whole {
        map: &'a Affine,
        ids: &'a BTreeSet<u32>,
    },
}

/// What the moved things do to one point a dimension measures.
#[derive(Clone, Default)]
struct Touch {
    /// Where it goes; its own place when it lies on something moved and stays there still.
    to: Option<[f64; 2]>,
    /// The moved straight pieces it lies on, as they were and as they are.
    sides: Vec<[[[f64; 2]; 2]; 2]>,
    /// The centres of the moved circles it lies on.
    centers: Vec<[f64; 2]>,
}

/// Takes the points of the dimensions, elevation marks and leaders of `underlay` that lie on
/// what `moved` moves along with it, in `edits`: the edits of `underlay` with the move made.
/// `lines` are its lines before, `index` theirs. One that measures nothing then, or that
/// Kečup cannot draw anew as the drawing shows it, stays as it is, and so does one of
/// `moved` itself.
pub(super) fn follow_dimensions(
    edits: &mut UnderlayEdits,
    underlay: &Underlay,
    (lines, index): (&UnderlayLines, &ObjectIndex<'_>),
    moved: &Moved<'_>,
) -> Result<(), UnderlayObjectError> {
    let objects = &lines.objects().objects;
    let mut near = Vec::new();
    for (object, id) in objects.iter().zip(0_u32..) {
        let moves_itself = matches!(moved, Moved::Whole { ids, .. } if ids.contains(&id));
        if !object.removed && object.parent.is_none() && !moves_itself {
            let points = rough_points(lines, &underlay.edits, object, id);
            near.extend(points.into_iter().map(|point| (id, point)));
        }
    }
    if near.is_empty() {
        return Ok(());
    }
    let moved = MovedPlaces::new(moved, &underlay.edits, lines, index);
    // Only those near what moves are read: the look of one of the drawing takes a while.
    let touches = moved.touches(near.iter().map(|(_, point)| *point));
    let touched = (near.iter().zip(&touches))
        .filter(|(_, touch)| touch.to.is_some() || !touch.sides.is_empty())
        .map(|((id, _), _)| *id)
        .collect::<BTreeSet<_>>();
    let read = (touched.into_iter())
        .filter_map(|id| Some((id, lines.redrawn(&underlay.edits, id, underlay.scale())?)))
        .collect::<Vec<_>>();
    let measured = read.iter().map(|(_, now)| points_of(now));
    let mut touches = (moved.touches(measured.clone().flatten())).into_iter();
    for ((id, now), points) in read.iter().zip(measured) {
        let touches = touches.by_ref().take(points.len()).collect::<Vec<_>>();
        let along = |point: [f64; 2], arm: [f64; 2]| {
            let beside = beside_vertex(point, arm);
            (lie_on(&beside, index, lines, &underlay.edits).into_iter()).any(|held| held)
        };
        let followed = match now {
            ReadDimension::Linear(own) => moved.linear(own, &touches).map(ReadDimension::Linear),
            ReadDimension::Angular(own) => moved
                .angular(own, &touches, along)
                .map(ReadDimension::Angular),
            ReadDimension::Radial(own) => moved.radial(own, &touches).map(ReadDimension::Radial),
            ReadDimension::Elevation(own) => {
                moved.elevation(own, &touches).map(ReadDimension::Elevation)
            }
            ReadDimension::Leader(own) => (touches[0].to)
                .filter(|to| !same(*to, own.points_mm[0]))
                .map(|to| ReadDimension::Leader(own.with_grip_at(0, to))),
        };
        if let Some(followed) = followed.filter(ReadDimension::is_valid) {
            let added_by = objects.get(super::index(*id)).and_then(|own| own.added_by);
            redimension(edits, added_by, *id, followed)?;
        }
    }
    Ok(())
}

/// The points of the dimension, elevation mark or leader `object` that may lie on something
/// that moves, as the drawing keeps them; none for any other object.
fn rough_points(
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
    object: &UnderlayObject,
    id: u32,
) -> Vec<[f64; 2]> {
    match &object.detail {
        ObjectDetail::Dimension {
            dimension_type,
            points_mm,
            ..
        } => {
            let mut points = measured_points(*dimension_type, points_mm);
            if let (5, [first, second, vertex]) = (dimension_type, points.as_slice()) {
                let across = [first, second].map(|arm| across_vertex(*vertex, *arm));
                points.extend(across);
            }
            points
        }
        _ if object.kind == ObjectKind::LEADER => (lines.leader(edits, id))
            .and_then(|leader| leader.points_mm.first().copied())
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

/// The points among `points_mm` that a DIMENSION of type `kind` measures between; not where
/// its line, arc and text lie.
pub(super) fn measured_points(kind: u8, points_mm: &[(u8, [f64; 2])]) -> Vec<[f64; 2]> {
    let codes: &[u8] = match kind {
        0 | 1 => &[13, 14],
        2 => &[13, 14, 15, 10],
        3 | 4 => &[10, 15],
        5 => &[13, 14, 15],
        6 => &[10, 13],
        _ => &[],
    };
    (codes.iter())
        .filter_map(|code| points_mm.iter().find(|(own, _)| own == code))
        .map(|(_, point)| *point)
        .collect()
}

/// The points `dimension` measures, in the order its rule below takes their touches.
fn points_of(dimension: &ReadDimension) -> Vec<[f64; 2]> {
    match dimension {
        ReadDimension::Linear(own) => vec![own.first_mm, own.second_mm],
        ReadDimension::Angular(own) => vec![
            own.vertex_mm,
            own.first_mm,
            own.second_mm,
            across_vertex(own.vertex_mm, own.first_mm),
            across_vertex(own.vertex_mm, own.second_mm),
        ],
        ReadDimension::Radial(own) => vec![own.chord_mm],
        ReadDimension::Elevation(own) => vec![own.point_mm, own.datum_mm],
        ReadDimension::Leader(own) => vec![own.points_mm[0]],
    }
}

/// [`Moved`] with what it moves of the drawing.
struct MovedPlaces<'a> {
    /// The map of whole objects.
    map: Option<&'a Affine>,
    /// Corners and ends, as they were and as they are.
    corners: Vec<[[f64; 2]; 2]>,
    /// Straight pieces as they were, and as they are where they are not mapped.
    sides: Vec<[[f64; 2]; 2]>,
    sides_after: Vec<[[f64; 2]; 2]>,
    circles: Vec<([f64; 2], f64)>,
}

impl<'a> MovedPlaces<'a> {
    fn new(
        moved: &Moved<'a>,
        edits: &UnderlayEdits,
        lines: &UnderlayLines,
        index: &ObjectIndex<'_>,
    ) -> Self {
        let mut places = Self {
            map: None,
            corners: Vec::new(),
            sides: Vec::new(),
            sides_after: Vec::new(),
            circles: Vec::new(),
        };
        let paired = |before: &[[f64; 2]], after: &[[f64; 2]]| {
            (before.iter().zip(after))
                .map(|(before, after)| [*before, *after])
                .collect()
        };
        match moved {
            Moved::Corners {
                before,
                after,
                closed,
            } => {
                let sides = |corners: &[[f64; 2]]| {
                    let last = usize::from(!closed);
                    (0..corners.len().saturating_sub(last))
                        .map(|at| [corners[at], corners[(at + 1) % corners.len()]])
                        .collect()
                };
                places.corners = paired(before, after);
                places.sides = sides(before);
                places.sides_after = sides(after);
            }
            Moved::Ends { before, after } => places.corners = paired(before, after),
            Moved::Whole { map, ids } => {
                let drawn = Drawn::of(index, lines, edits, ids.iter().copied());
                places.map = Some(map);
                places.sides = drawn.sides;
                places.circles = drawn.circles;
            }
        }
        places
    }

    /// What it does to each of `points`.
    fn touches(&self, points: impl Iterator<Item = [f64; 2]>) -> Vec<Touch> {
        let points = Points::new(points);
        let mut touches = vec![Touch::default(); points.len()];
        for [was, is] in &self.corners {
            points.near([*was; 2], |number, point| {
                if same(*was, point) {
                    touches[number].to.get_or_insert(*is);
                }
            });
        }
        for (at, side) in self.sides.iter().enumerate() {
            points.near(*side, |number, point| {
                let Some(share) = along_side(*side, point) else {
                    return;
                };
                let touch = &mut touches[number];
                if let Some(map) = self.map {
                    touch.to = Some(apply(map, point));
                    touch.sides.push([*side, side.map(|end| apply(map, end))]);
                } else if let Some(after) = self.sides_after.get(at) {
                    if touch.to.is_none() {
                        touch.to = along_changed(*after, share, point);
                    }
                    touch.sides.push([*side, *after]);
                }
            });
        }
        for circle in &self.circles {
            points.on_circle(*circle, |number, on_it, point| {
                touches[number].to = self.map.map(|map| apply(map, point));
                if on_it {
                    touches[number].centers.push(circle.0);
                }
            });
        }
        touches
    }

    /// The part of its map that turns, mirrors and moves but does not scale, `about` going
    /// where the map takes it: a scale changes the number of a dimension, never the size of
    /// its text. The map itself when it does not scale.
    fn rigid(map: &Affine, about: [f64; 2]) -> Affine {
        let scale = scale_of(map);
        if (scale - 1.0).abs() <= ROUNDING {
            return *map;
        }
        let to = apply(map, about);
        [0, 1].map(|row| {
            let [a, b] = [map[row][0] / scale, map[row][1] / scale];
            [a, b, to[row] - a * about[0] - b * about[1]]
        })
    }

    /// `own` as its two points go; whole, with its line and text, when both go alike.
    fn linear(&self, own: &LinearDimension, touches: &[Touch]) -> Option<LinearDimension> {
        let points = [own.first_mm, own.second_mm];
        let to = [touches[0].to, touches[1].to];
        let now = [to[0].unwrap_or(points[0]), to[1].unwrap_or(points[1])];
        if same(now[0], points[0]) && same(now[1], points[1]) {
            return None;
        }
        if let (Some(map), [Some(_), Some(_)]) = (self.map, to) {
            // Its line stays as far from the point nearer to it.
            let feet = own.ends();
            let far = |at: usize| {
                let [x, y] = sub2(feet[at], points[at]);
                x.hypot(y)
            };
            let about = points[usize::from(far(1) < far(0))];
            let turned = own.transformed(&Self::rigid(map, about));
            return Some(turned.measuring(now));
        }
        let shift = [0, 1].map(|at| sub2(now[at], points[at]));
        let alike = (0..2).all(|axis| same_coordinate_mm(shift[0][axis], shift[1][axis]));
        if alike {
            let [x, y] = shift[0];
            return Some(own.transformed(&[[1.0, 0.0, x], [0.0, 1.0, y]]));
        }
        Some(own.measuring(now))
    }

    /// `own` as the lines along its arms and its points go. An arm along a moved line runs
    /// along it after, and the vertex is where the two arms meet then; `along` says whether
    /// some line runs along an arm from the vertex.
    fn angular(
        &self,
        own: &AngularDimension,
        touches: &[Touch],
        along: impl Fn([f64; 2], [f64; 2]) -> bool,
    ) -> Option<AngularDimension> {
        let vertex = own.vertex_mm;
        let points = [own.first_mm, own.second_mm];
        let lines = [0, 1].map(|arm| {
            [0, arm + 1, arm + 3]
                .into_iter()
                .find_map(|at| moved_arm(&touches[at], vertex, points[arm]))
        });
        let to = [touches[0].to, touches[1].to, touches[2].to];
        let goes = |arm: usize| lines[arm].is_some() || to[arm + 1].is_some();
        if let Some(map) = self.map
            && goes(0)
            && goes(1)
            && (to[0].is_some() || lines.iter().all(Option::is_some))
        {
            let whole = [vertex, points[0], points[1]].map(|point| apply(map, point));
            let turned = own.transformed(&Self::rigid(map, vertex));
            return Some(AngularDimension {
                first_mm: whole[1],
                second_mm: whole[2],
                ..turned
            });
        }
        let vertex_stays = to[0].is_none_or(|to| same(to, vertex));
        // An arm that no moved line runs along is a line that stays, or just two points.
        let rays = [0, 1].map(|arm| {
            lines[arm].or_else(|| {
                let stays = to[arm + 1].is_none_or(|to| same(to, points[arm]));
                let line = stays && (vertex_stays || along(vertex, points[arm]));
                line.then_some([vertex, points[arm]])
            })
        });
        let now = if let ([Some(first), Some(second)], true) = (rays, lines != [None, None]) {
            let vertex = meet(first, second)?;
            let arm = |arm: usize, ray: [[f64; 2]; 2]| {
                let way = sub2(ray[1], ray[0]);
                let kept = to[arm + 1].unwrap_or(points[arm]);
                let out = sub2(kept, vertex);
                let on = same_coordinate_mm(cross2(way, out) / way[0].hypot(way[1]), 0.0);
                if on && dot2(way, out) > 0.0 {
                    return kept;
                }
                let long = |[x, y]: [f64; 2]| x.hypot(y);
                let reach = long(sub2(points[arm], own.vertex_mm)) / long(way);
                [0, 1].map(|axis| vertex[axis] + reach * way[axis])
            };
            [vertex, arm(0, first), arm(1, second)]
        } else {
            [
                to[0].unwrap_or(vertex),
                to[1].unwrap_or(points[0]),
                to[2].unwrap_or(points[1]),
            ]
        };
        let stays = (now.iter().zip([vertex, points[0], points[1]])).all(|(a, b)| same(*a, b));
        (!stays).then(|| own.measuring(now))
    }

    /// `own` as the circle it measures goes.
    fn radial(&self, own: &RadialDimension, touches: &[Touch]) -> Option<RadialDimension> {
        let map = self.map?;
        let its_own = |center: &[f64; 2]| same(*center, own.center_mm);
        if !touches[0].centers.iter().any(its_own) {
            return None;
        }
        let turned = own.transformed(&Self::rigid(map, own.center_mm));
        let chord = apply(map, own.chord_mm);
        Some(if same(turned.chord_mm, chord) {
            turned
        } else {
            turned.with_grip_at(RadialGrip::Chord, chord)
        })
    }

    /// `own` as its tip and its datum go; whole when both do.
    fn elevation(&self, own: &ElevationMark, touches: &[Touch]) -> Option<ElevationMark> {
        let points = [own.point_mm, own.datum_mm];
        let to = [touches[0].to, touches[1].to];
        let now = [to[0].unwrap_or(points[0]), to[1].unwrap_or(points[1])];
        if same(now[0], points[0]) && same(now[1], points[1]) {
            return None;
        }
        let whole = self.map.filter(|_| to.iter().all(Option::is_some));
        let turned = whole.map(|map| own.transformed(&Self::rigid(map, own.point_mm)));
        Some(turned.as_ref().unwrap_or(own).measuring(now))
    }
}

/// Where the point `point`, `share` of the way along a side that is `after` now, goes: it
/// stays while it lies on the side still, so a wall made longer takes no dimension of a window
/// in it along, else as far along as it was. `None` when the side runs on the same line but no
/// longer reaches it: what it measured is cut away.
fn along_changed(after: [[f64; 2]; 2], share: f64, point: [f64; 2]) -> Option<[f64; 2]> {
    if along_side(after, point).is_some() {
        return Some(point);
    }
    (!on_line(after, point)).then(|| at_share(after, share))
}

/// Whether `point` lies on the endless line through `side`.
fn on_line(side: [[f64; 2]; 2], point: [f64; 2]) -> bool {
    let way = sub2(side[1], side[0]);
    let length = way[0].hypot(way[1]);
    length > NEGLIGIBLE && same_coordinate_mm(cross2(way, sub2(point, side[0])) / length, 0.0)
}

/// The moved line of `touch` that ran along the arm from `vertex` to `arm`, as it runs now,
/// the same way as the arm.
fn moved_arm(touch: &Touch, vertex: [f64; 2], arm: [f64; 2]) -> Option<[[f64; 2]; 2]> {
    let [was, is] =
        (touch.sides.iter()).find(|[was, _]| on_line(*was, vertex) && on_line(*was, arm))?;
    let forth = dot2(sub2(was[1], was[0]), sub2(arm, vertex)) > 0.0;
    Some(if forth { *is } else { [is[1], is[0]] })
}

/// Where the endless lines through `first` and `second` cross; `None` when they run alike.
fn meet(first: [[f64; 2]; 2], second: [[f64; 2]; 2]) -> Option<[f64; 2]> {
    let (u, v) = (sub2(first[1], first[0]), sub2(second[1], second[0]));
    let turn = cross2(u, v);
    if turn.abs() <= ROUNDING * u[0].hypot(u[1]) * v[0].hypot(v[1]) {
        return None;
    }
    let share = cross2(sub2(second[0], first[0]), v) / turn;
    Some(at_share(first, share))
}

/// How many dimensions and elevation marks of a drawing, its lines `lines` with `before`,
/// went along in the edit that made its edits `after`; not those of `except`, which the edit
/// itself moved.
#[must_use]
pub fn followed_dimensions(
    lines: &UnderlayLines,
    before: &UnderlayEdits,
    after: &UnderlayEdits,
    except: &BTreeSet<u32>,
) -> usize {
    (lines.objects().objects.iter().zip(0_u32..))
        .filter(|(object, id)| {
            matches!(object.detail, ObjectDetail::Dimension { .. })
                && object.parent.is_none()
                && !object.removed
                && !except.contains(id)
        })
        .filter(|(object, id)| match object.added_by.map(super::index) {
            Some(own) => before.added.get(own) != after.added.get(own),
            None => {
                before.redimensioned_objects.get(id) != after.redimensioned_objects.get(id)
                    && after.redimensioned_objects.contains_key(id)
            }
        })
        .count()
}
