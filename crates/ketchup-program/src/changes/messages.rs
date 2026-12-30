//! Whether an issue says the same in both reports but for what its parts are
//! called: an edit that only renames a part changes the words of every issue
//! about it, and nothing it found (review run 1991).

use super::{Renames, now};
use crate::Report;
use crate::validate::Issue;

fn within(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The messages of two reports, the first with the names its parts had.
pub(super) struct Messages<'a> {
    reports: [&'a Report; 2],
    /// What the parts of each report are called now.
    renames: [&'a Renames; 2],
    /// Only the parts called otherwise now, the longest name first.
    renamed: Vec<(&'a str, &'a str)>,
    /// The longest name of a part in either report.
    longest: usize,
}

impl<'a> Messages<'a> {
    pub(super) fn of(reports: [&'a Report; 2], renames: [&'a Renames; 2]) -> Self {
        let mut renamed: Vec<(&str, &str)> = (renames[0].iter())
            .filter(|(was, now)| was != now)
            .map(|(was, now)| (was.as_str(), now.as_str()))
            .collect();
        renamed.sort_by_key(|(was, _)| std::cmp::Reverse(was.len()));
        let names = reports.iter().flat_map(|report| report.part_prints.keys());
        Self {
            reports,
            renames,
            renamed,
            longest: names.map(String::len).max().unwrap_or(0),
        }
    }

    pub(super) fn same(&self, was: &Issue, is: &Issue) -> bool {
        was.message == is.message
            || (!self.renamed.is_empty()
                && self.same_but_names(
                    &self.lists_in_order(0, &was.message),
                    &self.lists_in_order(1, &is.message),
                ))
    }

    /// Whether `is` reads as `was` with the renamed parts called as they are now.
    pub(super) fn same_but_names(&self, mut was: &str, mut is: &str) -> bool {
        let mut inside = false;
        loop {
            let named = (self.renamed.iter()).filter(|_| !inside).find_map(|names| {
                let rest = (was.strip_prefix(names.0)?, is.strip_prefix(names.1)?);
                (!rest.0.starts_with(within) && !rest.1.starts_with(within)).then_some(rest)
            });
            if let Some(rest) = named {
                (was, is) = rest;
                inside = true;
                continue;
            }
            match (was.chars().next(), is.chars().next()) {
                (None, None) => return true,
                (Some(a), Some(b)) if a == b => {
                    inside = within(a);
                    (was, is) = (&was[a.len_utf8()..], &is[a.len_utf8()..]);
                }
                _ => return false,
            }
        }
    }

    /// The name of a part of the report `side` that `text` starts with.
    fn name_at<'t>(&self, side: usize, text: &'t str) -> Option<&'t str> {
        (text.char_indices())
            .map(|(at, c)| at + c.len_utf8())
            .take_while(|&end| end <= self.longest)
            .filter(|&end| !text[end..].starts_with(within))
            .map(|end| &text[..end])
            .filter(|name| self.reports[side].part_prints.contains_key(*name))
            .last()
    }

    /// `message` of the report `side` with the parts it lists ("a, b") and the
    /// sets of them ("[a, b]; [c]") in the order of the names they have now: a
    /// check lists them by name, so a new name moves the part in the list.
    fn lists_in_order(&self, side: usize, message: &str) -> String {
        let called = |name: &&str| now(self.renames[side], name).to_owned();
        let mut text = String::with_capacity(message.len());
        let mut rest = message;
        while let Some(next) = rest.chars().next() {
            let first = (!text.ends_with(within))
                .then(|| self.name_at(side, rest))
                .flatten();
            let Some(first) = first else {
                text.push(next);
                rest = &rest[next.len_utf8()..];
                continue;
            };
            rest = &rest[first.len()..];
            let mut set = vec![first];
            let mut sets = Vec::new();
            loop {
                let after = |between: &str| {
                    let rest = rest.strip_prefix(between)?;
                    let name = self.name_at(side, rest)?;
                    Some((name, &rest[name.len()..]))
                };
                if let Some((name, left)) = after(", ") {
                    set.push(name);
                    rest = left;
                } else if let Some((name, left)) = after("]; [") {
                    sets.push(std::mem::replace(&mut set, vec![name]));
                    rest = left;
                } else {
                    break;
                }
            }
            sets.push(set);
            for set in &mut sets {
                set.sort_by_cached_key(&called);
            }
            sets.sort_by_cached_key(|set| set.iter().map(called).collect::<Vec<_>>());
            let sets: Vec<String> = sets.iter().map(|set| set.join(", ")).collect();
            text.push_str(&sets.join("]; ["));
        }
        text
    }
}
