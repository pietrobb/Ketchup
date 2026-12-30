//! The joints of a pair of parts by the names they have now: `joint()`, the
//! library and most programs call a joint after its parts, so an edit that
//! renames a part renames its joints with it (review run 1987).

use super::{StaticStates, were};
use crate::Report;
use crate::changes::Renames;
use crate::relations::Relation;
use std::collections::{BTreeMap, BTreeSet};

/// `name` with each of `parts` in it read as its place in the pair. The name of
/// a joint in a copy holds that of the copy once, before those of its parts.
fn by_places(name: &str, parts: [&str; 2]) -> String {
    let copy = (name.match_indices('/'))
        .map(|(at, _)| at + 1)
        .take_while(|&end| parts.iter().all(|part| part.starts_with(&name[..end])))
        .last()
        .unwrap_or(0);
    let mut places = [(&parts[0][copy..], "\0"), (&parts[1][copy..], "\u{1}")];
    places.sort_by_key(|(part, _)| std::cmp::Reverse(part.len()));
    let within = |c: char| c.is_alphanumeric() || c == '_';
    let mut read = name[..copy].to_owned();
    let mut rest = &name[copy..];
    while let Some(next) = rest.chars().next() {
        let found = (places.iter()).find(|(part, _)| {
            !part.is_empty()
                && !read.ends_with(within)
                && (rest.strip_prefix(part)).is_some_and(|after| !after.starts_with(within))
        });
        let taken = if let Some((part, place)) = found {
            read.push_str(place);
            part.len()
        } else {
            read.push(next);
            next.len_utf8()
        };
        rest = &rest[taken..];
    }
    read
}

/// What the joint `was` of a pair, whose parts `were` called so, is called among
/// the joints `now` of the pair, whose parts `are` called so. A name that is
/// still there is kept, and so is one that differs in more than the parts.
fn name_now<'a>(
    was: &str,
    were: [&str; 2],
    mut now: impl Iterator<Item = &'a str> + Clone,
    are: [&str; 2],
) -> Option<&'a str> {
    if were == are || now.clone().any(|name| name == was) {
        return None;
    }
    let read = by_places(was, were);
    now.find(|name| by_places(name, are) == read)
}

/// Calls the joints of `old`, relations of `before`, as those of `new` are.
pub(super) fn follow_in_relations(
    old: &mut BTreeMap<[String; 2], Relation>,
    (before, renames): (&Report, &Renames),
    new: &BTreeMap<[String; 2], Relation>,
) {
    let were = were(before, renames);
    for (parts, relation) in old {
        let Some(is) = new.get(parts) else { continue };
        let are = parts.each_ref().map(String::as_str);
        let called = are.map(|part| were.get(part).copied().unwrap_or(part));
        for joint in &mut relation.joints {
            let names = is.joints.iter().map(|joint| joint.name.as_str());
            if let Some(name) = name_now(&joint.name, called, names, are) {
                name.clone_into(&mut joint.name);
            }
        }
        (relation.joints).sort_by(|a, b| (&a.name, &a.kind).cmp(&(&b.name, &b.kind)));
    }
}

/// Calls the joints checked in `old`, the statics of `before`, as in `new`.
pub(super) fn follow_in_statics(
    old: &mut StaticStates,
    (before, renames): (&Report, &Renames),
    new: &StaticStates,
) {
    let were = were(before, renames);
    let mut now: BTreeMap<&[String], BTreeSet<&str>> = BTreeMap::new();
    for (_, joint, parts) in new.keys() {
        if let Some(joint) = joint {
            now.entry(parts).or_default().insert(joint);
        }
    }
    let followed: Vec<_> = (old.keys())
        .filter_map(|key| {
            let (about, Some(joint), parts) = key else {
                return None;
            };
            let [a, b] = parts.as_slice() else {
                return None;
            };
            let are = [a.as_str(), b.as_str()];
            let called = are.map(|part| were.get(part).copied().unwrap_or(part));
            let names = now.get(parts.as_slice())?.iter().copied();
            let name = name_now(joint, called, names, are)?;
            Some((key.clone(), (*about, Some(name.to_owned()), parts.clone())))
        })
        .collect();
    for (was, is) in followed {
        if let Some(state) = old.remove(&was) {
            old.insert(is, state);
        }
    }
}
