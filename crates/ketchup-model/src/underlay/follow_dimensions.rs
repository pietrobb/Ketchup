//! Dimensions, elevation marks and leaders of a drawing go along with the lines they measure
//! (R1223og-AN-G1). Nothing stored says which line a dimension measures, so the edit that
//! moves a line takes the points on it along, in the same batch, as it does the hatch of a
//! closed polyline ([`super::rehatch`]). Where a line that stays ends in the same place, the
//! dimension still goes with the moved one, that is the one looked at; but not when the one
//! that stays is what it measures: a line with both its points, or along the arm of an angle,
//! or running level under a level.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

use ketchup_geometry::linalg::{cross2, dot2, sub2};

use super::angular_dimension::AngularDimension;
use super::dimension::LinearDimension;
use super::dimension_places::{
    Drawn, Hold, OnCircle, Place, Points, across_vertex, beside_vertex, held_by,
};
use super::drawn::{AddedObject, scale_of};
use super::edits::{UnderlayEdits, UnderlayObjectError};
use super::elevation_mark::ElevationMark;
use super::loose_dimensions::ShownDrawing;
use super::object_query::ObjectIndex;
use super::objects::{Affine, ObjectDetail, ObjectKind, UnderlayObject, apply};
use super::radial_dimension::{RadialDimension, RadialGrip};
use super::read_dimension::{KeptDimension, ReadDimension, redimension};
use super::rehatch::{along_side, at_share, same};
use super::trim::Arc;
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
    /// Whole objects by this map, a similarity.
    Whole(&'a Affine),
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

impl Touch {
    fn is_none(&self) -> bool {
        self.to.is_none() && self.sides.is_empty() && self.centers.is_empty()
    }
}

/// Takes the points of the dimensions, elevation marks and leaders of `underlay` that lie on
/// the objects `ids`, moved as `moved` tells, along with them, in `edits`: the edits of
/// `underlay` with the move made. `lines` are its lines before, `index` theirs. One that
/// measures nothing then, or that Kečup cannot draw anew as the drawing shows it, stays as it
/// is, and so does one of `ids` itself.
pub(super) fn follow_dimensions(
    edits: &mut UnderlayEdits,
    underlay: &Underlay,
    (lines, index): (&UnderlayLines, &ObjectIndex<'_>),
    ids: &BTreeSet<u32>,
    moved: &Moved<'_>,
) -> Result<(), UnderlayObjectError> {
    let near = near_points(lines, &underlay.edits, ids);
    if near.is_empty() {
        return Ok(());
    }
    let moved = MovedPlaces::new(moved, &underlay.edits, lines, index, ids);
    // Only those near what moves are read: the look of one of the drawing takes a while.
    let children = OnceCell::new();
    let read = (moved.touched(&near).into_iter())
        .filter_map(|id| {
            let now = lines.redrawn_with(&underlay.edits, id, underlay.scale(), &children)?;
            Some((id, now))
        })
        .collect::<Vec<_>>();
    let measured = read.iter().map(|(_, now)| points_of(now));
    let mut touches = (moved.touches(measured.clone().flatten())).into_iter();
    let places = (read.iter()).flat_map(|(_, now)| held_places_of(now));
    let holds = Holds::of(places, index, lines, &underlay.edits);
    let mut first = 0;
    for ((id, now), points) in read.iter().zip(measured) {
        let mut touches = touches.by_ref().take(points.len()).collect::<Vec<_>>();
        let count = held_places_of(now).len();
        let held = &holds.0[first..first + count];
        first += count;
        let followed = match now {
            ReadDimension::Linear(own) => {
                keep_to_its_line(&mut touches, held, ids);
                moved.linear(own, &touches).map(ReadDimension::Linear)
            }
            ReadDimension::Angular(own) => {
                let arms = [0, 1].map(|arm| {
                    let [beside, end] = [&held[3 * arm..3 * arm + 2], &held[3 * arm + 2..][..1]];
                    ArmHeld::by([beside, end], ids)
                });
                moved
                    .angular(own, &touches, arms)
                    .map(ReadDimension::Angular)
            }
            ReadDimension::Radial(own) => moved.radial(own, &touches).map(ReadDimension::Radial),
            ReadDimension::Elevation(own) => {
                // A level is that of a line running level: while one stays there, so does it.
                for (touch, held) in touches.iter_mut().zip(held) {
                    if (held.iter()).any(|hold| hold.level && !ids.contains(&hold.object)) {
                        *touch = Touch::default();
                    }
                }
                moved.elevation(own, &touches).map(ReadDimension::Elevation)
            }
            ReadDimension::Leader(own) => (touches[0].to)
                .filter(|to| !same(*to, own.points_mm[0]))
                .map(|to| ReadDimension::Leader(own.with_grip_at(0, to))),
        };
        if let Some(followed) = followed.filter(ReadDimension::is_valid) {
            redimension(edits, underlay, lines, *id, followed)?;
        }
    }
    Ok(())
}

/// Everything that holds each of some places.
struct Holds(Vec<Vec<Hold>>);

impl Holds {
    fn of(
        places: impl Iterator<Item = [f64; 2]>,
        index: &ObjectIndex<'_>,
        lines: &UnderlayLines,
        edits: &UnderlayEdits,
    ) -> Self {
        let places = places.map(Place::new).collect::<Vec<_>>();
        let mut holds = vec![Vec::new(); places.len()];
        held_by(&places, index, lines, edits, |number, hold| {
            holds[number].push(hold);
        });
        Self(holds)
    }
}

/// The two points of a length `touches` tells of, `held` as they were, where an object that
/// stays is what it measures: it holds both, and a touched one is a corner or an end of it.
/// That point stays, unless one of the moved objects `ids` holds both as well.
fn keep_to_its_line(touches: &mut [Touch], held: &[Vec<Hold>], ids: &BTreeSet<u32>) {
    let [first, second] = held else {
        return;
    };
    let holds = |held: &[Hold], object: u32| held.iter().any(|hold| hold.object == object);
    let by_moved =
        (first.iter()).any(|hold| ids.contains(&hold.object) && holds(second, hold.object));
    if by_moved {
        return;
    }
    for (touch, [own, other]) in touches.iter_mut().zip([[first, second], [second, first]]) {
        let stays = own
            .iter()
            .any(|hold| hold.corner && !ids.contains(&hold.object) && holds(other, hold.object));
        if stays {
            *touch = Touch::default();
        }
    }
}

/// What runs along an arm of an angle.
#[derive(Clone, Copy)]
struct ArmHeld {
    /// Whether a line that stays does.
    stays: bool,
    /// Whether one that stays ends at the point of the arm: it is what the angle measures.
    ends: bool,
    /// Whether one of the moved objects reaches that point.
    moves: bool,
}

impl ArmHeld {
    /// `beside` is what holds the places beside the vertex, `end` that of its point.
    fn by([beside, end]: [&[Vec<Hold>]; 2], ids: &BTreeSet<u32>) -> Self {
        let (mut held, end) = (
            Self {
                stays: false,
                ends: false,
                moves: false,
            },
            end.iter().flatten().collect::<Vec<_>>(),
        );
        for along in beside.iter().flatten() {
            let mut there = end.iter().filter(|end| end.object == along.object);
            if ids.contains(&along.object) {
                held.moves |= there.next().is_some();
            } else {
                held.stays = true;
                held.ends |= there.any(|end| end.corner);
            }
        }
        held
    }
}

/// The points of the dimensions, elevation marks and leaders of `lines` that may lie on
/// something that moves, as the drawing keeps them, each with its object; none of `ids`,
/// which move themselves.
fn near_points(
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
    ids: &BTreeSet<u32>,
) -> Vec<(u32, [f64; 2])> {
    (lines.objects().objects.iter().zip(0_u32..))
        .filter(|(object, id)| !object.removed && object.parent.is_none() && !ids.contains(id))
        .flat_map(|(object, id)| {
            (rough_points(lines, edits, object, id).into_iter()).map(move |point| (id, point))
        })
        .collect()
}

/// The points of the dimension, elevation mark or leader `object` that may lie on something
/// that moves; none for any other object.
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
        ObjectDetail::Leader { points_mm, .. } => points_mm.iter().take(1).copied().collect(),
        _ if object.kind == ObjectKind::LEADER => match lines.kept_dimension(edits, id) {
            Some(
                KeptDimension::Drawn(AddedObject::Leader { leader, .. })
                | KeptDimension::Redimensioned(ReadDimension::Leader(leader)),
            ) => vec![leader.points_mm[0]],
            _ => Vec::new(),
        },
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

/// The places of `dimension` that what stays may hold: for a length and a level its points,
/// for an angle those beside its vertex and the point of each arm.
fn held_places_of(dimension: &ReadDimension) -> Vec<[f64; 2]> {
    match dimension {
        ReadDimension::Linear(_) | ReadDimension::Elevation(_) => points_of(dimension),
        ReadDimension::Angular(own) => [own.first_mm, own.second_mm]
            .into_iter()
            .flat_map(|arm| {
                let [on, across] = beside_vertex(own.vertex_mm, arm);
                [on, across, arm]
            })
            .collect(),
        ReadDimension::Radial(_) | ReadDimension::Leader(_) => Vec::new(),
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
    arcs: Vec<Arc>,
    arcs_after: Vec<Arc>,
}

impl<'a> MovedPlaces<'a> {
    fn new(
        moved: &Moved<'a>,
        edits: &UnderlayEdits,
        lines: &UnderlayLines,
        index: &ObjectIndex<'_>,
        ids: &BTreeSet<u32>,
    ) -> Self {
        let mut places = Self {
            map: None,
            corners: Vec::new(),
            sides: Vec::new(),
            sides_after: Vec::new(),
            arcs: Vec::new(),
            arcs_after: Vec::new(),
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
            Moved::Whole(map) => {
                let drawn = Drawn::of(index, lines, edits, ids.iter().copied());
                places.map = Some(map);
                places.sides = drawn.sides;
                places.arcs = drawn.arcs;
            }
        }
        places
    }

    /// The objects of which one of the points `near`, each with its object, lies on what
    /// moves.
    fn touched(&self, near: &[(u32, [f64; 2])]) -> BTreeSet<u32> {
        let touches = self.touches(near.iter().map(|(_, point)| *point));
        (near.iter().zip(&touches))
            .filter(|(_, touch)| !touch.is_none())
            .map(|((id, _), _)| *id)
            .collect()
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
                        let slid = !same(side[0], after[0]) && !same(side[1], after[1]);
                        touch.to = if slid {
                            Some(at_share(*after, share))
                        } else {
                            along_changed(*after, share, point)
                        };
                    }
                    touch.sides.push([*side, *after]);
                }
            });
        }
        for (at, arc) in self.arcs.iter().enumerate() {
            let after = self.arcs_after.get(at);
            points.on_circle(arc, |number, on, point| {
                let touch = &mut touches[number];
                if on != OnCircle::Past {
                    let taken = |after: &Arc| {
                        [0, 1].map(|axis| {
                            after.c[axis] + (point[axis] - arc.c[axis]) * after.r / arc.r
                        })
                    };
                    let to = (self.map.map(|map| apply(map, point))).or_else(|| after.map(taken));
                    touch.to = to.or(touch.to);
                }
                if on != OnCircle::Center {
                    touch.centers.push(arc.c);
                }
            });
        }
        touches
    }

    /// The part of its map that turns, mirrors and moves but does not scale, `about` going
    /// where the map takes it: a scale changes the number of a dimension, never the size of
    /// its text. The map itself when it does not scale.
    fn rigid(map: &Affine, about: [f64; 2]) -> Affine {
        if !scales(map) {
            return *map;
        }
        let scale = scale_of(map);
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
            if !scales(map) {
                return Some(own.transformed(map));
            }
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

    /// `own` as the lines along its arms and its points go, `held` what holds its arms. An
    /// arm along a moved line runs along it after, one along a line that stays stays, and
    /// the vertex is where the two arms meet then.
    fn angular(
        &self,
        own: &AngularDimension,
        touches: &[Touch],
        held: [ArmHeld; 2],
    ) -> Option<AngularDimension> {
        let vertex = own.vertex_mm;
        let points = [own.first_mm, own.second_mm];
        // A line that stays and is what the angle measures keeps its arm, unless what moves
        // could be both of its lines.
        let both_move = held.iter().all(|arm| arm.moves);
        let lines = [0, 1].map(|arm: usize| {
            [0, arm + 1, arm + 3]
                .into_iter()
                .find_map(|at| moved_arm(&touches[at], vertex, points[arm]))
                .filter(|_| both_move || !held[arm].ends)
        });
        let stays = [0, 1].map(|arm: usize| lines[arm].is_none() && held[arm].stays);
        if stays == [true, true] {
            return None;
        }
        let to = [0, 1].map(|arm: usize| touches[arm + 1].to.filter(|_| !stays[arm]));
        let goes = |arm: usize| lines[arm].is_some() || to[arm].is_some();
        // The vertex on a line that stays goes only as the lines of the arms do.
        let vertex_to = (touches[0].to).filter(|_| lines != [None, None] || stays == [false; 2]);
        if let Some(map) = self.map
            && goes(0)
            && goes(1)
            && (vertex_to.is_some() || lines.iter().all(Option::is_some))
        {
            let whole = [vertex, points[0], points[1]].map(|point| apply(map, point));
            let turned = own.transformed(&Self::rigid(map, vertex));
            return Some(AngularDimension {
                first_mm: whole[1],
                second_mm: whole[2],
                ..turned
            });
        }
        let vertex_stays = vertex_to.is_none_or(|to| same(to, vertex));
        // An arm that no line runs along is just two points.
        let rays = [0, 1].map(|arm: usize| {
            lines[arm].or_else(|| {
                let unmoved = vertex_stays && to[arm].is_none_or(|to| same(to, points[arm]));
                (stays[arm] || unmoved).then_some([vertex, points[arm]])
            })
        });
        let now = if let ([Some(first), Some(second)], true) = (rays, lines != [None, None]) {
            let vertex = meet(first, second)?;
            let arm = |arm: usize, ray: [[f64; 2]; 2]| {
                let way = sub2(ray[1], ray[0]);
                let kept = to[arm].unwrap_or(points[arm]);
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
                vertex_to.unwrap_or(vertex),
                to[0].unwrap_or(points[0]),
                to[1].unwrap_or(points[1]),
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

/// Whether `map`, a similarity, makes what it maps larger or smaller.
fn scales(map: &Affine) -> bool {
    (scale_of(map) - 1.0).abs() > ROUNDING
}

/// What went along in an edit of a drawing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Followed {
    /// Dimensions and elevation marks.
    pub dimensions: usize,
    /// Leaders, whose tip did.
    pub leaders: usize,
}

/// What of a drawing, its lines `lines` with `before`, went along in the edit that made its
/// edits `after`; not those of `except`, which the edit itself moved.
#[must_use]
pub fn followed_dimensions(
    lines: &UnderlayLines,
    before: &UnderlayEdits,
    after: &UnderlayEdits,
    except: &BTreeSet<u32>,
) -> Followed {
    let mut followed = Followed::default();
    for (object, id) in lines.objects().objects.iter().zip(0_u32..) {
        let is_dimension = matches!(object.detail, ObjectDetail::Dimension { .. });
        if !(is_dimension || object.kind == ObjectKind::LEADER)
            || object.parent.is_some()
            || object.removed
            || except.contains(&id)
        {
            continue;
        }
        let changed = match object.added_by.map(super::index) {
            // A copy of one read is drawn anew as the last object.
            Some(own) => {
                before.added.get(own) != after.added.get(own) || after.removed_objects.contains(&id)
            }
            None => {
                before.redimensioned_objects.get(&id) != after.redimensioned_objects.get(&id)
                    && after.redimensioned_objects.contains_key(&id)
            }
        };
        if changed && is_dimension {
            followed.dimensions += 1;
        } else if changed {
            followed.leaders += 1;
        }
    }
    followed
}

/// The dimensions of a drawing that measure what the edit from `before` to `after` moved, the
/// objects `moved`, and stay as the file has them: Kečup cannot draw them anew as the file
/// shows them.
#[must_use]
pub fn kept_as_read(
    before: &ShownDrawing<'_>,
    after: &ShownDrawing<'_>,
    moved: &BTreeSet<u32>,
) -> BTreeSet<u32> {
    let (lines, edits) = (&*before.lines, &before.underlay.edits);
    let mut near = near_points(lines, edits, moved);
    near.retain(|(id, _)| {
        (lines.objects().objects.get(super::index(*id)))
            .is_some_and(|object| matches!(object.detail, ObjectDetail::Dimension { .. }))
    });
    if near.is_empty() {
        return BTreeSet::new();
    }
    let was = before.index();
    let places = MovedPlaces::between((before, &was), (after, &after.index()), moved);
    let children = OnceCell::new();
    let touched = places.touched(&near);
    let mut points = BTreeMap::<u32, Vec<[f64; 2]>>::new();
    for (id, point) in near.into_iter().filter(|(id, _)| touched.contains(id)) {
        points.entry(id).or_default().push(point);
    }
    let scale = before.underlay.scale();
    points.retain(|id, _| (lines.redrawn_with(edits, *id, scale, &children)).is_none());
    let mut touches = (places.touches(points.values().flatten().copied())).into_iter();
    let holds = Holds::of(points.values().flatten().copied(), &was, lines, edits);
    let mut holds = holds.0.into_iter();
    (points.into_iter())
        .filter(|(_, points)| {
            let mut touches = touches.by_ref().take(points.len()).collect::<Vec<_>>();
            let held = holds.by_ref().take(points.len()).collect::<Vec<_>>();
            keep_to_its_line(&mut touches, &held, moved);
            (touches.iter().zip(points))
                .any(|(touch, point)| touch.to.is_some_and(|to| !same(to, *point)))
        })
        .map(|(id, _)| id)
        .collect()
}

impl MovedPlaces<'_> {
    /// Where the edit from `before` to `after` took the objects `moved`: each corner to the
    /// one in its place. One cut in two or drawn anew took nothing along.
    fn between(
        (before, was): (&ShownDrawing<'_>, &ObjectIndex<'_>),
        (after, is): (&ShownDrawing<'_>, &ObjectIndex<'_>),
        moved: &BTreeSet<u32>,
    ) -> Self {
        let mut places = Self {
            map: None,
            corners: Vec::new(),
            sides: Vec::new(),
            sides_after: Vec::new(),
            arcs: Vec::new(),
            arcs_after: Vec::new(),
        };
        for id in moved.iter().flat_map(|id| was.below(*id)) {
            let runs = [was.own_polylines(id), is.own_polylines(id)];
            let [old, new] = &runs;
            let alike = old.len() == new.len()
                && (old.iter().zip(new)).all(|(old, new)| old.len() == new.len());
            if !alike {
                continue;
            }
            for (old, new) in old.iter().zip(new) {
                (places.corners).extend(old.iter().zip(*new).map(|(old, new)| [*old, *new]));
                for (old, new) in old.windows(2).zip(new.windows(2)) {
                    places.sides.push([old[0], old[1]]);
                    places.sides_after.push([new[0], new[1]]);
                }
            }
            let [old, new] = [(before, was), (after, is)].map(|(drawn, index)| {
                super::trim::arcs_of(index, &drawn.lines, &drawn.underlay.edits, id)
            });
            if old.len() == new.len() {
                places.arcs.extend(old);
                places.arcs_after.extend(new);
            }
        }
        places
    }
}
