//! The free spaces a program keeps clear. A part that stands where it stood is
//! not put right by an edit that only makes the space smaller (review run 2024).

use super::{Looked, Settled, Why};
use crate::clearance::{FreeSpace, fills_its_box};
use crate::eval::number_text;
use crate::frame::Obb;
use crate::measured::Measured;
use crate::model::{Part, ProgramModel};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
struct Kept {
    space: FreeSpace,
    zone: Option<Part>,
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

/// A free space an edit made smaller, or gave another shape.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Smaller {
    pub part: String,
    pub space: String,
    pub was_mm: [f64; 3],
    pub is_mm: [f64; 3],
}

impl fmt::Display for Smaller {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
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
                .map(|space| Kept {
                    space: space.clone(),
                    zone: model.tool(&space.zone).cloned(),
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
        for Kept { space, .. } in &mut spaces.kept {
            space.ignore = space.ignore.iter().map(|name| now(name)).collect();
        }
        spaces.parts = (spaces.parts.into_iter())
            .map(|(name, counted)| (now(&name), counted))
            .collect();
        spaces
    }

    fn named(&self, name: &str) -> impl Iterator<Item = &Kept> {
        self.kept.iter().filter(move |kept| kept.space.name == name)
    }

    pub(super) fn looked(
        &self,
        there: &Self,
        name: Option<&str>,
        parts: &[&str],
        later: bool,
    ) -> Looked {
        let Some(name) = name else {
            return Looked::Yes;
        };
        let Some(Kept { space, .. }) = self.named(name).next() else {
            return Looked::No(Why::NotStated {
                what: "the free space",
                name: name.to_owned(),
            });
        };
        if let Some(part) = parts.iter().find(|&&part| space.ignore.contains(part)) {
            return Looked::No(Why::Ignored {
                part: (*part).to_owned(),
                space: name.to_owned(),
            });
        }
        let counted = space.only_tags.is_empty()
            || (parts.iter()).any(|&part| {
                (self.parts.get(part)).is_some_and(|part| !part.tags.is_disjoint(&space.only_tags))
            });
        if !counted {
            return Looked::No(Why::NotCounted {
                space: name.to_owned(),
                tags: space.only_tags.clone(),
            });
        }
        // An edit that asks for more brings what then fails.
        (parts.first().filter(|_| later))
            .and_then(|part| self.smaller(there, name, part))
            .unwrap_or(Looked::Yes)
    }

    /// Whether `part`, as it stands here, is still in the space as it was
    /// `there`, which is as big nowhere here. One as big elsewhere asks for as
    /// much: it goes with what it serves, whose move puts it right.
    fn smaller(&self, there: &Self, name: &str, part: &str) -> Option<Looked> {
        let stands = self.parts.get(part)?;
        let zones = || self.named(name).filter_map(|kept| kept.zone.as_ref());
        (there.named(name))
            .filter_map(|kept| kept.zone.as_ref())
            .filter(|was| !zones().any(|is| as_big(is, was)))
            .find_map(|was| {
                let out_mm = -was.obb().separation(&stands.bounds);
                let smaller = Smaller {
                    part: part.to_owned(),
                    space: name.to_owned(),
                    was_mm: size_mm(was),
                    is_mm: size_mm(zones().next()?),
                };
                (out_mm > CONTACT_FIT_MM).then(|| {
                    if stands.exact && fills_its_box(was) {
                        Looked::Settled(Settled::Space { smaller, out_mm })
                    } else {
                        Looked::No(Why::SmallerSpace(smaller))
                    }
                })
            })
    }
}

fn size_mm(zone: &Part) -> [f64; 3] {
    let (min, max) = zone.local_bounds();
    std::array::from_fn(|axis| max[axis] - min[axis])
}

/// Whether the space `is` holds all of `was`, put where it is or turned with
/// what it serves.
fn as_big(is: &Part, was: &Part) -> bool {
    let [x, y, z] = size_mm(is);
    let was_mm = size_mm(was);
    let holds = |is_mm: [f64; 3]| {
        (is_mm.iter().zip(was_mm)).all(|(is_mm, was_mm)| *is_mm >= was_mm - CONTACT_FIT_MM)
    };
    is.solid_shapes_like(was) || (fills_its_box(is) && (holds([x, y, z]) || holds([y, x, z])))
}
