//! The free spaces a program keeps clear. A part that stands where it stood is
//! not put right by an edit that only makes the space smaller (review run 2024)
//! or moves it alone (review run 2029).

use super::{Looked, Settled, Why};
use crate::clearance::{FreeSpace, fills_its_box, near_space};
use crate::eval::number_text;
use crate::frame::Obb;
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
        let zone = self.zone.obb();
        self.stands_as(was)
            || (fills_its_box(&self.zone)
                && was.zone.obb().corners().iter().all(|corner| {
                    (zone.axes.iter().zip(zone.half)).all(|(axis, half)| {
                        let along: f64 =
                            (0..3).map(|i| (corner[i] - zone.centre[i]) * axis[i]).sum();
                        along.abs() <= half + CONTACT_FIT_MM
                    })
                }))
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

    /// Whether a part other than `part` went with the space: one the edit
    /// changed that is beside it before and after, as a step is beside its
    /// landing, or one a corner of which moved as that of the space did.
    fn went_with(&self, there: &Self, (was, is): (&Kept, &Kept), part: &str) -> bool {
        let (zone_was, zone_is) = (was.zone.obb(), is.zone.obb());
        let beside = |zone: &Obb, part: &Obb| zone.separation(part).abs() <= CONTACT_FIT_MM;
        let zone_moves = moves(&zone_was, &zone_is);
        (self.parts.iter())
            .filter(|(name, _)| *name != part)
            .filter_map(|(name, now)| Some((&there.parts.get(name)?.bounds, &now.bounds)))
            .any(|(part_was, part_is)| {
                let part_moves = moves(part_was, part_is);
                (part_moves.iter().any(|by| length(*by) > CONTACT_FIT_MM)
                    && beside(&zone_was, part_was)
                    && beside(&zone_is, part_is))
                    || (zone_moves.iter().zip(part_moves)).any(|(zone, part)| {
                        length(*zone) > CONTACT_FIT_MM
                            && length(std::array::from_fn(|i| zone[i] - part[i])) <= CONTACT_FIT_MM
                    })
            })
    }
}

/// How far each corner of a box moved.
fn moves(was: &Obb, is: &Obb) -> [[f64; 3]; 8] {
    let (was, is) = (was.corners(), is.corners());
    std::array::from_fn(|corner| std::array::from_fn(|i| is[corner][i] - was[corner][i]))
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
