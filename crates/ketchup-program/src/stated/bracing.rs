//! The bracing a program declares. A brace or diaphragm that holds nothing, or a
//! fastener away from where its parts touch, is not put right where nothing
//! declares it any more (review run 2005), nor is what a diaphragm holds nothing
//! of where nothing looks for that (review run 2006).

use super::{Looked, Why};
use crate::Report;
use crate::loads::{FASTENER_OFF_CONTACT, named_parts};
use crate::member_check::COLUMN_COS;
use crate::model::ProgramModel;
use crate::validate::Issue;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// What no brace or diaphragm is declared to do any more.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum NotBraced {
    By { held: String, by: String },
    Held(String),
    With(String),
    NoBrace,
    Sheet(String),
    NoDiaphragm,
    Unfastened { sheet: String, held: String },
    Unplaced([String; 2]),
}

impl fmt::Display for NotBraced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::By { held, by } => write!(f, "no brace() holds {held} by {by}"),
            Self::Held(held) => write!(f, "no brace() holds {held}"),
            Self::With(by) => write!(f, "no brace() is by {by}"),
            Self::NoBrace => write!(f, "no brace() is declared"),
            Self::Sheet(sheet) => write!(f, "no diaphragm() names {sheet}"),
            Self::NoDiaphragm => write!(f, "no diaphragm() is declared"),
            Self::Unfastened { sheet, held } => {
                write!(f, "no joint() fastens {sheet} to {held}")
            }
            Self::Unplaced([a, b]) => {
                write!(f, "no joint() of {a} and {b} says where its fasteners are")
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Brace {
    held: BTreeSet<String>,
    by: BTreeSet<String>,
    edge: String,
    /// What it names that is no part or tag.
    unknown: BTreeSet<String>,
}

impl Brace {
    fn holds(&self, held: &str, by: &str) -> bool {
        self.held.contains(held) && self.by.contains(by)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Diaphragm {
    sheets: BTreeSet<String>,
    /// As the program names its sheets and anchors.
    names: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Bracing {
    braces: Vec<Brace>,
    diaphragms: Vec<Diaphragm>,
    /// The parts a joint fastens, and whether one says where its fasteners are.
    placed: BTreeMap<[String; 2], bool>,
}

fn sorted(mut pair: [String; 2]) -> [String; 2] {
    pair.sort_unstable();
    pair
}

impl Bracing {
    pub(super) fn of(model: &ProgramModel) -> Self {
        let parts = |names: &[String]| -> BTreeSet<String> {
            (named_parts(model, names).0.into_iter())
                .map(|part| model.parts[part].name.clone())
                .collect()
        };
        let mut placed = BTreeMap::new();
        for joint in model.joints.iter().filter(|joint| joint.fastens()) {
            *placed.entry(sorted(joint.parts.clone())).or_default() |=
                !joint.fasteners_mm.is_empty();
        }
        Self {
            braces: (model.declared_braces.iter())
                .map(|brace| Brace {
                    held: parts(&brace.members),
                    by: parts(&brace.by),
                    edge: brace.edge.clone(),
                    unknown: [&brace.members, &brace.by]
                        .into_iter()
                        .flat_map(|names| named_parts(model, names).1)
                        .map(str::to_owned)
                        .collect(),
                })
                .collect(),
            diaphragms: (model.diaphragms.iter())
                .map(|diaphragm| Diaphragm {
                    sheets: parts(&diaphragm.sheets),
                    names: (diaphragm.sheets.iter().chain(&diaphragm.anchored_to))
                        .cloned()
                        .collect(),
                })
                .collect(),
            placed,
        }
    }

    /// The same with the parts called as `now` calls them.
    pub(super) fn called(&self, now: impl Fn(&str) -> String) -> Self {
        let names = |names: &BTreeSet<String>| names.iter().map(|name| now(name)).collect();
        Self {
            braces: (self.braces.iter())
                .map(|brace| Brace {
                    held: names(&brace.held),
                    by: names(&brace.by),
                    edge: brace.edge.clone(),
                    unknown: names(&brace.unknown),
                })
                .collect(),
            diaphragms: (self.diaphragms.iter())
                .map(|diaphragm| Diaphragm {
                    sheets: names(&diaphragm.sheets),
                    names: names(&diaphragm.names),
                })
                .collect(),
            placed: (self.placed.iter())
                .map(|([a, b], placed)| (sorted([now(a), now(b)]), *placed))
                .collect(),
        }
    }

    /// Whether what `told` found in the bracing of the earlier report `was` was
    /// looked for in the later one `is`. `members`: the parts of the load path
    /// of each.
    pub(super) fn looked(
        &self,
        there: &Self,
        told: &Issue,
        parts: &[&str],
        [is, was]: [&Report; 2],
        members: [&BTreeSet<String>; 2],
    ) -> Looked {
        if told.message.starts_with("diaphragm()")
            && told.message.contains("; it holds nothing of ")
            && let &[a, b] = parts
        {
            // The sheet is told first, which tells two members apart that are both
            // sheets; either may be called otherwise now.
            let turned = told.parts.first().is_some_and(|sheet| sheet == b)
                || told.parts.last().is_some_and(|held| held == a);
            let [first, second] = if turned { [b, a] } else { [a, b] };
            let holds = |sheet: &str, held: &str| {
                members[1].contains(held)
                    && (there.diaphragms.iter()).any(|asked| asked.sheets.contains(sheet))
            };
            let [sheet, held] = if !holds(first, second) && holds(second, first) {
                [second, first]
            } else {
                [first, second]
            };
            return self.held_by_sheet(sheet, held, is, members[0]);
        }
        let gone = if told.kind == FASTENER_OFF_CONTACT {
            self.unplaced(parts)
        } else if told.message.starts_with("diaphragm()") {
            self.no_diaphragm(there, parts, is)
        } else if let &[a, b] = parts {
            let no_use = |held: &str| {
                !members[1].contains(held)
                    || (was.loads.members.iter()).any(|load| {
                        Some(&load.part) == told.parts.last()
                            && load.axis[0].hypot(load.axis[1]) < COLUMN_COS
                    })
            };
            self.no_brace(there, [a, b], is, no_use)
        } else {
            self.none_like(there, parts, is)
        };
        gone.map_or(Looked::Yes, |why| Looked::No(Why::NotBraced(why)))
    }

    /// Whether one diaphragm names both sheets.
    pub(super) fn one_diaphragm(&self, a: &str, b: &str) -> bool {
        (self.diaphragms.iter())
            .any(|diaphragm| [a, b].iter().all(|&sheet| diaphragm.sheets.contains(sheet)))
    }

    fn unplaced(&self, parts: &[&str]) -> Option<NotBraced> {
        let &[a, b] = parts else {
            return None;
        };
        let pair = sorted([a, b].map(str::to_owned));
        // Without the joint its fasteners are gone too.
        (self.placed.get(&pair) == Some(&false)).then_some(NotBraced::Unplaced(pair))
    }

    /// A brace that holds nothing of a member, unless the member has `no_use` for
    /// bracing or the geometry shows that the edge is held.
    fn no_brace(
        &self,
        there: &Self,
        [a, b]: [&str; 2],
        is: &Report,
        no_use: impl Fn(&str) -> bool,
    ) -> Option<NotBraced> {
        (there.braces.iter()).find_map(|asked| {
            let [held, by] = [[a, b], [b, a]]
                .into_iter()
                .find(|[held, by]| asked.holds(held, by))?;
            // Put on the other edge, it is another one than there was.
            let declared = (self.braces.iter()).any(|brace| {
                brace.holds(held, by) && (brace.edge == asked.edge || !there.braces.contains(brace))
            });
            let shown = || {
                (is.loads.members.iter())
                    .filter(|load| load.part == held)
                    .flat_map(|load| &load.braced_by)
                    .any(|brace| brace.part == by && brace.edge == asked.edge)
            };
            (!declared && !no_use(held) && !shown()).then(|| NotBraced::By {
                held: held.to_owned(),
                by: by.to_owned(),
            })
        })
    }

    /// A brace that names what is no part or tag: one with something else of it
    /// that was not there before is what became of it.
    fn none_like(&self, there: &Self, names: &[&str], is: &Report) -> Option<NotBraced> {
        (there.braces.iter())
            .filter(|asked| names.iter().any(|&name| asked.unknown.contains(name)))
            .find_map(|asked| {
                let known = || asked.held.iter().chain(&asked.by);
                let left =
                    |of: &BTreeSet<String>| of.iter().find(|part| is.has_part(part)).cloned();
                let declared = (self.braces.iter()).any(|brace| {
                    brace == asked
                        || !there.braces.contains(brace)
                            && (known().next().is_none()
                                || !brace.held.is_disjoint(&asked.held)
                                || !brace.by.is_disjoint(&asked.by))
                });
                if declared {
                    None
                } else if known().next().is_none() {
                    Some(NotBraced::NoBrace)
                } else {
                    (left(&asked.held).map(NotBraced::Held))
                        .or_else(|| left(&asked.by).map(NotBraced::With))
                }
            })
    }

    /// Whether it was looked for what the diaphragm of `sheet` holds of `held`, a
    /// member of the load path before.
    fn held_by_sheet(
        &self,
        sheet: &str,
        held: &str,
        is: &Report,
        members: &BTreeSet<String>,
    ) -> Looked {
        let braced = (is.loads.members.iter())
            .filter(|load| load.part == held)
            .flat_map(|load| &load.braced_by)
            .any(|brace| brace.part == sheet);
        let [sheet, held] = [sheet, held].map(str::to_owned);
        let of_sheet: Vec<&Diaphragm> = (self.diaphragms.iter())
            .filter(|diaphragm| diaphragm.sheets.contains(&sheet))
            .collect();
        let not_braced = |why| Looked::No(Why::NotBraced(why));
        if braced {
            Looked::Yes
        } else if !members.contains(&held) {
            Looked::No(Why::NoMember(held))
        } else if of_sheet.is_empty() {
            not_braced(NotBraced::Sheet(sheet))
        } else if !(self.placed).contains_key(&sorted([sheet.clone(), held.clone()])) {
            not_braced(NotBraced::Unfastened { sheet, held })
        } else {
            // One that holds nothing at all is told of all it names, or of its sheet.
            let whole = of_sheet
                .into_iter()
                .map(|diaphragm| diaphragm.names.clone());
            Looked::Among(whole.chain([BTreeSet::from([sheet])]).collect())
        }
    }

    /// `parts`: all a diaphragm names, or a sheet of it.
    fn no_diaphragm(&self, there: &Self, parts: &[&str], is: &Report) -> Option<NotBraced> {
        let names: BTreeSet<&str> = parts.iter().copied().collect();
        let whole = (there.diaphragms.iter()).find(|asked| {
            asked
                .names
                .iter()
                .map(String::as_str)
                .eq(names.iter().copied())
        });
        let sheets: BTreeSet<&String> = match whole {
            Some(asked) => asked.sheets.iter().collect(),
            None => (there.diaphragms.iter())
                .flat_map(|asked| &asked.sheets)
                .filter(|sheet| names.contains(sheet.as_str()))
                .collect(),
        };
        if sheets.is_empty() {
            return (self.diaphragms.is_empty()).then_some(NotBraced::NoDiaphragm);
        }
        let named = |sheet: &String| {
            (self.diaphragms.iter()).any(|diaphragm| diaphragm.sheets.contains(sheet))
        };
        (sheets.into_iter())
            .find(|sheet| is.has_part(sheet) && !named(sheet))
            .map(|sheet| NotBraced::Sheet(sheet.clone()))
    }
}
