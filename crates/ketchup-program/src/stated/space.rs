//! The free spaces a program keeps clear. A part that stands where it stood is
//! not put right by an edit that only makes the space smaller (review run 2024)
//! or moves it alone (review run 2029).

use super::{Looked, Settled, Why};
use crate::clearance::{FreeSpace, fills_its_box, near_space};
use crate::eval::number_text;
use crate::frame::{Mat3, Obb, apply};
use crate::measured::Measured;
use crate::model::{Part, ProgramModel};
use crate::validate::Issue;
use ketchup_model::tolerance::CONTACT_FIT_MM;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The number of a free space, and where a part is in it.
pub(crate) type Numbered = (usize, ([f64; 3], [f64; 3]));

#[derive(Clone, Debug, PartialEq)]
struct Kept {
    space: FreeSpace,
    zone: Part,
    /// Where the parts are whose boxes reach into it.
    near: BTreeMap<String, ([f64; 3], [f64; 3])>,
}

impl Kept {
    /// Whether both are the same space in the same place.
    fn stands_as(&self, was: &Self) -> bool {
        (self.zone.at_mm, self.zone.rotation) == (was.zone.at_mm, was.zone.rotation)
            && same_solid(&self.zone, &was.zone)
    }

    /// Whether it holds the space as it was, where it was.
    fn covers(&self, was: &Self) -> bool {
        self.stands_as(was)
            || (fills_its_box(&self.zone) && holds(&self.zone.obb(), was.zone.obb().corners()))
    }

    /// Whether both count the same parts.
    fn counts_as(&self, was: &Self) -> bool {
        (&self.space.only_tags, &self.space.ignore) == (&was.space.only_tags, &was.space.ignore)
    }
}

/// What tells whether a part is in a free space that counts it.
#[derive(Clone, Debug, PartialEq)]
struct Counted {
    tags: BTreeSet<String>,
    bounds: Obb,
    /// Whether its box is its solid.
    exact: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Spaces {
    kept: Vec<Kept>,
    /// Every part, when the program keeps a space free.
    parts: BTreeMap<String, Counted>,
}

/// A free space an edit made smaller, gave another shape or moved alone.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Former {
    pub part: String,
    pub space: String,
    pub was_mm: [f64; 3],
    pub is_mm: [f64; 3],
    /// From where to where it was and is, when it is as big elsewhere.
    pub moved: Option<[([f64; 3], [f64; 3]); 2]>,
}

impl fmt::Display for Former {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(moved) = self.moved {
            let point = |at_mm: [f64; 3]| {
                let [x, y, z] = at_mm.map(|at| number_text(Measured::of(at, "mm").value));
                format!("({x}, {y}, {z})")
            };
            let [was, is] =
                moved.map(|(from, to)| format!("from {} to {} mm", point(from), point(to)));
            return write!(
                f,
                "the free space {:?} as it was, {was}; it is {is} now and no part moved with it",
                self.space
            );
        }
        let size = |size_mm: [f64; 3]| {
            let [x, y, z] = size_mm.map(|side| number_text(Measured::of(side, "mm").value));
            format!("{x} x {y} x {z} mm")
        };
        let (was, is) = (size(self.was_mm), size(self.is_mm));
        write!(f, "the free space {:?} as it was, {was}; ", self.space)?;
        if was == is {
            write!(f, "it has another shape now")
        } else {
            write!(f, "it is {is} now")
        }
    }
}

impl Spaces {
    pub(super) fn of(model: &ProgramModel) -> Self {
        Self {
            kept: (model.free_spaces.iter())
                .filter_map(|space| {
                    let zone = model.tool(&space.zone)?;
                    Some(Kept {
                        space: space.clone(),
                        zone: zone.clone(),
                        near: near_space(model, space, zone)
                            .map(|near| (near.part.name.clone(), near.where_mm()))
                            .collect(),
                    })
                })
                .collect(),
            parts: (model.parts.iter())
                .filter(|_| !model.free_spaces.is_empty())
                .map(|part| {
                    let counted = Counted {
                        tags: part.tags.clone(),
                        bounds: part.obb(),
                        exact: fills_its_box(part),
                    };
                    (part.name.clone(), counted)
                })
                .collect(),
        }
    }

    /// The same with the parts called as `now` calls them.
    pub(super) fn called(&self, now: impl Fn(&str) -> String) -> Self {
        let mut spaces = self.clone();
        for Kept { space, near, .. } in &mut spaces.kept {
            space.ignore = space.ignore.iter().map(|name| now(name)).collect();
            *near = (std::mem::take(near).into_iter())
                .map(|(name, where_mm)| (now(&name), where_mm))
                .collect();
        }
        spaces.parts = (spaces.parts.into_iter())
            .map(|(name, counted)| (now(&name), counted))
            .collect();
        spaces
    }

    fn named(&self, name: &str) -> impl Iterator<Item = &Kept> {
        self.kept.iter().filter(move |kept| kept.space.name == name)
    }

    /// The spaces called `name` of `there`, each with the one it is here. Each
    /// is one only: another of its name does not stand in for it (review run 2026).
    fn pairs<'a>(&'a self, there: &'a Self, name: &str) -> Vec<(&'a Kept, Option<&'a Kept>)> {
        let mut was: Vec<&Kept> = there.named(name).collect();
        let mut is: Vec<&Kept> = self.named(name).collect();
        let mut pairs = Vec::new();
        // A zone built in a loop may be called as the one before it was.
        let alike: [fn(&Kept, &Kept) -> bool; 5] = [
            |is, was| is.stands_as(was) && is.counts_as(was),
            Kept::stands_as,
            |is, was| is.space.zone == was.space.zone,
            |is, was| as_big(&is.zone, &was.zone),
            |_, _| true,
        ];
        for alike in alike {
            was.retain(|&was| {
                let same = is.iter().position(|is| alike(is, was));
                same.map(|index| pairs.push((was, Some(is.remove(index)))))
                    .is_none()
            });
        }
        pairs.extend(was.into_iter().map(|was| (was, None)));
        pairs
    }

    /// Which of the spaces called `name` have `part` near them, and where, in
    /// `there` and here. A space has one number in both; none are told where the
    /// name says it all (review run 2027).
    pub(super) fn numbered(&self, there: &Self, name: &str, part: &str) -> [Vec<Numbered>; 2] {
        let count = [there, self].map(|spaces| spaces.named(name).count());
        if count.contains(&0) || count == [1, 1] {
            return [Vec::new(), Vec::new()];
        }
        let pairs = self.pairs(there, name);
        let new = (self.named(name))
            .filter(|new| {
                !(pairs.iter()).any(|(_, is)| is.is_some_and(|is| std::ptr::eq(is, *new)))
            })
            .map(|new| (None, Some(new)));
        let all: Vec<_> = (pairs.iter())
            .map(|&(was, is)| (Some(was), is))
            .chain(new)
            .collect();
        let near = |of: Option<&Kept>| of.and_then(|kept| kept.near.get(part).copied());
        [
            (all.iter().enumerate())
                .filter_map(|(number, (was, _))| Some((number, near(*was)?)))
                .collect(),
            (all.iter().enumerate())
                .filter_map(|(number, (_, is))| Some((number, near(*is)?)))
                .collect(),
        ]
    }

    /// `told`: the issue of `there` that a part is in a free space.
    pub(super) fn looked(&self, there: &Self, told: &Issue, parts: &[&str], later: bool) -> Looked {
        let (Some(name), Some(&part)) = (told.subject.as_deref(), parts.first()) else {
            return Looked::Yes;
        };
        if self.named(name).next().is_none() {
            return Looked::No(Why::NotStated {
                what: "the free space",
                name: name.to_owned(),
            });
        }
        (self.pairs(there, name).into_iter())
            .filter(|(was, _)| was.near.get(part) == told.where_mm.as_ref())
            .map(|(was, is)| match is {
                Some(is) => self.kept_as(there, (was, is), part, later),
                None => Looked::No(Why::ZoneNotStated {
                    space: name.to_owned(),
                    zone: was.space.zone.clone(),
                }),
            })
            .find(|looked| *looked != Looked::Yes)
            .unwrap_or(Looked::Yes)
    }

    /// Whether the space `was`, which is `is` here, is still kept free of `part`.
    fn kept_as(&self, there: &Self, (was, is): (&Kept, &Kept), part: &str, later: bool) -> Looked {
        let space = &is.space;
        if space.ignore.contains(part) {
            return Looked::No(Why::Ignored {
                part: part.to_owned(),
                space: space.name.clone(),
            });
        }
        let stands = self.parts.get(part);
        if !space.only_tags.is_empty()
            && stands.is_none_or(|part| part.tags.is_disjoint(&space.only_tags))
        {
            return Looked::No(Why::NotCounted {
                space: space.name.clone(),
                tags: space.only_tags.clone(),
            });
        }
        // An edit that asks for more brings what then fails.
        (stands.filter(|_| later))
            .and_then(|stands| self.left(there, (was, is), part, stands))
            .unwrap_or(Looked::Yes)
    }

    /// Whether `part`, as it `stands` now, is still in the space as it `was`,
    /// which `is` smaller now or elsewhere. One as big that went with what it
    /// serves asks for as much: that move puts it right.
    fn left(
        &self,
        there: &Self,
        (was, is): (&Kept, &Kept),
        part: &str,
        stands: &Counted,
    ) -> Option<Looked> {
        let as_big = as_big(&is.zone, &was.zone);
        if as_big && (is.covers(was) || self.went_with(there, (was, is), part)) {
            return None;
        }
        let out_mm = -was.zone.obb().separation(&stands.bounds);
        let former = Former {
            part: part.to_owned(),
            space: is.space.name.clone(),
            was_mm: size_mm(&was.zone),
            is_mm: size_mm(&is.zone),
            moved: as_big.then(|| [was, is].map(|kept| kept.zone.world_bounds())),
        };
        (out_mm > CONTACT_FIT_MM).then(|| {
            if stands.exact && fills_its_box(&was.zone) {
                Looked::Settled(Settled::Space { former, out_mm })
            } else {
                Looked::No(Why::FormerSpace(former))
            }
        })
    }

    /// Whether a part other than `part` went with the space: the side of it that
    /// lies against the space, or all of one that stands apart. One only changed
    /// beside it did not (review run 2030).
    fn went_with(&self, there: &Self, (was, is): (&Kept, &Kept), part: &str) -> bool {
        let (zone_was, zone_is) = (was.zone.obb(), is.zone.obb());
        (self.parts.iter())
            .filter(|(name, _)| *name != part)
            .filter_map(|(name, now)| Some((&there.parts.get(name)?.bounds, &now.bounds)))
            .filter(|(part_was, part_is)| {
                (part_was.corners().into_iter().zip(part_is.corners()))
                    .any(|(was, is)| !same_point(was, is))
            })
            .any(|(part_was, part_is)| {
                carried(&zone_was, &zone_is, part_was, part_is)
                    || turned(&zone_was, &zone_is, part_was, part_is)
            })
    }
}

/// Whether all of a part moved as all of the space did, or the side of it against
/// the space as a corner of one that holds its old size. Such a side may also have
/// been made wider or narrower with the space: each corner of it then goes with
/// one of the space in line with it.
fn carried(zone_was: &Obb, zone_is: &Obb, part_was: &Obb, part_is: &Obb) -> bool {
    let turn = turn_between(&zone_was.axes, &zone_is.axes);
    let anchors = zone_was.corners().into_iter().zip(zone_is.corners());
    let (was, is) = (part_was.corners(), part_is.corners());
    let goes = |corner: usize, from: [f64; 3], to: [f64; 3]| {
        same_point(put(was[corner], from, to, &turn), is[corner])
    };
    // Corners that go with different ones of the space did not move as one
    // (review run 2034).
    let as_one = |corners: &[usize]| {
        (anchors.clone()).any(|(from, to)| corners.iter().all(|corner| goes(*corner, from, to)))
    };
    let in_line = |corner: usize, from: [f64; 3]| {
        let apart = |axis: &[f64; 3]| (0..3).map(|i| axis[i] * (was[corner][i] - from[i])).sum();
        (zone_was.axes.iter())
            .filter(|axis| f64::abs(apart(axis)) > CONTACT_FIT_MM)
            .count()
            <= 1
    };
    let resized = |corners: &[usize]| {
        (corners.iter()).all(|&corner| {
            (anchors.clone()).any(|(from, to)| in_line(corner, from) && goes(corner, from, to))
        })
    };
    // One corner does not tell where a space went that did not move as one
    // (review run 2037).
    let space_as_one = (anchors.clone()).all(|(from, to)| {
        (anchors.clone()).all(|(was, is)| same_point(put(was, from, to, &turn), is))
    });
    let as_wide =
        (zone_is.half.iter().zip(zone_was.half)).all(|(is, was)| *is >= was - CONTACT_FIT_MM);
    let side_went = |axis: usize, side: usize| {
        let corners: Vec<_> = (0..8).filter(|corner| corner >> axis & 1 == side).collect();
        (corners.iter()).any(|&corner| !same_point(was[corner], is[corner]))
            && (if as_one(&corners) {
                as_wide
            } else {
                resized(&corners)
            })
            && lies_against(part_was, axis, side, zone_was)
            && lies_against(part_is, axis, side, zone_is)
    };
    (space_as_one && as_one(&[0, 1, 2, 3, 4, 5, 6, 7]))
        || (0..3).any(|axis| (0..2).any(|side| side_went(axis, side)))
}

/// Whether all of a part made a quarter or a half turn with the space, written
/// as boxes of other sizes and not as turned ones.
fn turned(zone_was: &Obb, zone_is: &Obb, part_was: &Obb, part_is: &Obb) -> bool {
    let [x, y, z] = zone_is.axes;
    let back = |axis: [f64; 3]| axis.map(|along| -along);
    [[y, back(x), z], [back(x), back(y), z], [back(y), x, z]]
        .iter()
        .any(|axes| {
            let turn = turn_between(&zone_was.axes, axes);
            let to = |corner| put(corner, zone_was.centre, zone_is.centre, &turn);
            holds(zone_is, zone_was.corners().map(to))
                && (part_was.corners().into_iter()).all(|corner| {
                    part_is
                        .corners()
                        .iter()
                        .any(|is| same_point(to(corner), *is))
                })
        })
}

/// Whether all of `points` are in the box.
fn holds(zone: &Obb, points: [[f64; 3]; 8]) -> bool {
    points.iter().all(|point| {
        (zone.axes.iter().zip(zone.half)).all(|(axis, half)| {
            let along: f64 = (0..3).map(|i| (point[i] - zone.centre[i]) * axis[i]).sum();
            along.abs() <= half + CONTACT_FIT_MM
        })
    })
}

/// Whether the side of a box, and not only an edge of it, touches the space.
fn lies_against(part: &Obb, axis: usize, side: usize, zone: &Obb) -> bool {
    let out = if side == 1 {
        part.half[axis]
    } else {
        -part.half[axis]
    };
    let face = Obb {
        centre: std::array::from_fn(|i| part.centre[i] + out * part.axes[axis][i]),
        axes: part.axes,
        half: std::array::from_fn(|i| {
            if i == axis {
                0.0
            } else {
                (part.half[i] - 2.0 * CONTACT_FIT_MM).max(0.0)
            }
        }),
    };
    zone.separation(&face).abs() <= CONTACT_FIT_MM
}

/// The rotation that takes the axes `was` to `is`.
fn turn_between(was: &[[f64; 3]; 3], is: &[[f64; 3]; 3]) -> Mat3 {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| (0..3).map(|i| is[i][row] * was[i][column]).sum())
    })
}

/// Where `point` is when what was at `from` is at `to`, turned by `turn`.
fn put(point: [f64; 3], from: [f64; 3], to: [f64; 3], turn: &Mat3) -> [f64; 3] {
    let by = apply(turn, std::array::from_fn(|i| point[i] - from[i]));
    std::array::from_fn(|i| to[i] + by[i])
}

fn same_point(a: [f64; 3], b: [f64; 3]) -> bool {
    length(std::array::from_fn(|i| a[i] - b[i])) <= CONTACT_FIT_MM
}

fn length(by: [f64; 3]) -> f64 {
    by.iter().map(|side| side * side).sum::<f64>().sqrt()
}

fn size_mm(zone: &Part) -> [f64; 3] {
    let (min, max) = zone.local_bounds();
    std::array::from_fn(|axis| max[axis] - min[axis])
}

/// Whether both are the same solid, though called otherwise: features are named
/// after their part.
fn same_solid(is: &Part, was: &Part) -> bool {
    let mut is = is.clone();
    is.features.clone_from(&was.features);
    is.solid_shapes_like(was)
}

/// Whether the space `is` holds all of `was`, put where it is or turned with
/// what it serves.
fn as_big(is: &Part, was: &Part) -> bool {
    let [x, y, z] = size_mm(is);
    let was_mm = size_mm(was);
    let holds = |is_mm: [f64; 3]| {
        (is_mm.iter().zip(was_mm)).all(|(is_mm, was_mm)| *is_mm >= was_mm - CONTACT_FIT_MM)
    };
    same_solid(is, was) || (fills_its_box(is) && (holds([x, y, z]) || holds([y, x, z])))
}
