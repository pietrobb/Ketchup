//! Every `check()` the program made, also those that held: without them an edit
//! that only deleted a failing one, or the helper that made it, read as one
//! that put it right (review run 1964).

use crate::validate::Issue;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The library function that says what `buildup()` finds only where it finds it:
/// not said any more, it was put right.
pub(crate) const FOUND: &str = "_found";
/// The library helpers that do not make every check in every call: `buildup()`
/// only what its arguments ask for (review run 1966), both only for a connector
/// whose geometry the library knows (review run 1972).
const NOT_IN_EVERY_CALL: [&str; 2] = ["buildup", "connector"];

/// What the program checked. Two programs that make the same are equal whatever they check, so an
/// edit in the window that renames a part, or changes a value a message tells, is not refused.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Checked {
    /// Every `check()` made, also those that held.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<DeclaredChecks>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sheet_layers: Vec<SheetLayer>,
}

impl Checked {
    pub(crate) fn is_empty(&self) -> bool {
        self.checks.is_empty() && self.sheet_layers.is_empty()
    }
}

impl PartialEq for Checked {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// The checks of the same parts, made by one library helper or by the program.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct DeclaredChecks {
    /// The library helper the program called, if it did not call `check()` itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helper: Option<String>,
    pub parts: BTreeSet<String>,
    /// How often each was made: those of a helper by their place in the library,
    /// those of the program by their message without its numbers.
    pub made: BTreeMap<String, usize>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub held: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub failed: BTreeSet<String>,
}

impl DeclaredChecks {
    /// How often the check that says `message` was made. A helper makes one of
    /// its checks in every call, and others only where the first ones hold.
    fn times(&self, message: &str) -> usize {
        if self.helper.is_some() {
            self.made.values().copied().max().unwrap_or(0)
        } else {
            (self.made.get(&without_numbers(message)).copied()).unwrap_or(0)
        }
    }

    pub(crate) fn call_parts(&mut self, now: impl Fn(&str) -> String) {
        self.parts = self.parts.iter().map(|name| now(name)).collect();
    }
}

/// A layer of a `buildup()` that is not framed. What `buildup()` finds of sheets
/// and their joints it looks for only where the layer is laid from them, and
/// without them its parts are others: told by the layer, not by its parts
/// (review run 1968).
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct SheetLayer {
    pub name: String,
    pub parts: BTreeSet<String>,
    /// Whether it gives the size of its sheets.
    pub laid: bool,
    /// The messages of what was found.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub found: BTreeSet<String>,
}

impl SheetLayer {
    pub(crate) fn call_parts(&mut self, now: impl Fn(&str) -> String) {
        self.parts = self.parts.iter().map(|name| now(name)).collect();
    }
}

/// The layer `here` that is no longer laid from the sheets `told` was found of
/// `there`.
pub(crate) fn no_longer_laid<'a>(
    here: &'a [SheetLayer],
    there: &[SheetLayer],
    told: &Issue,
) -> Option<&'a str> {
    (there.iter().filter(|was| was.found.contains(&told.message)))
        .find_map(|was| {
            let same = |is: &&SheetLayer| is.name == was.name || !is.parts.is_disjoint(&was.parts);
            here.iter().find(same).filter(|is| !is.laid)
        })
        .map(|is| is.name.as_str())
}

/// The message with every number as `#`, its sign with it: the measured one
/// changes with the parts. The hyphen of a name such as `M8-40` is no sign.
fn without_numbers(message: &str) -> String {
    let mut text = String::with_capacity(message.len());
    let mut chars = message.chars().peekable();
    while let Some(char) = chars.next() {
        if !char.is_ascii_digit() {
            let signs = char == '-'
                && !text.ends_with(|before: char| before.is_alphanumeric() || before == '#')
                && chars.peek().is_some_and(char::is_ascii_digit);
            if !signs {
                text.push(char);
            }
            continue;
        }
        text.push('#');
        while chars
            .next_if(|next| next.is_ascii_digit() || *next == '.')
            .is_some()
        {}
    }
    text
}

/// Adds a check to `made_checks`, kept in order of helper and parts. `helper`:
/// its name and where in the library it makes the check, `FOUND` for one it
/// makes only where it fails.
pub(crate) fn record(
    made_checks: &mut Vec<DeclaredChecks>,
    helper: Option<(&str, String)>,
    parts: &[String],
    message: &str,
    held: bool,
) {
    let (helper, made) = match helper {
        Some((_, place)) if place == FOUND => return,
        Some((name, place)) => (Some(name.to_owned()), place),
        None => (None, without_numbers(message)),
    };
    let parts: BTreeSet<String> = parts.iter().cloned().collect();
    let found = made_checks
        .binary_search_by(|checks| (&checks.helper, &checks.parts).cmp(&(&helper, &parts)));
    let index = found.unwrap_or_else(|index| {
        let checks = DeclaredChecks {
            helper,
            parts,
            made: BTreeMap::new(),
            held: BTreeSet::new(),
            failed: BTreeSet::new(),
        };
        made_checks.insert(index, checks);
        index
    });
    let checks = &mut made_checks[index];
    *checks.made.entry(made).or_default() += 1;
    let said = if held {
        &mut checks.held
    } else {
        &mut checks.failed
    };
    if !said.contains(message) {
        said.insert(message.to_owned());
    }
}

/// A check of the other report made less often, or not at all.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NotMade {
    helper: Option<String>,
    times: usize,
    asked: usize,
}

impl fmt::Display for NotMade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (times, asked) = (self.times, self.asked);
        let what = match &self.helper {
            Some(helper) if NOT_IN_EVERY_CALL.contains(&helper.as_str()) => {
                return if times == 0 {
                    write!(f, "{helper}() does not make this check for these parts")
                } else {
                    write!(
                        f,
                        "{helper}() makes this check {times}x for these parts, not {asked}x"
                    )
                };
            }
            Some(helper) => {
                write!(f, "{helper}() is ")?;
                "called"
            }
            None => {
                write!(f, "this check() is ")?;
                "made"
            }
        };
        if times == 0 {
            write!(f, "not {what} for these parts")
        } else {
            write!(f, "{what} {times}x for these parts, not {asked}x")
        }
    }
}

/// Whether the check of `there` that `told` failed was not made `here`.
pub(crate) fn not_made(
    here: &[DeclaredChecks],
    there: &[DeclaredChecks],
    told: &Issue,
    parts: &[&str],
) -> Option<NotMade> {
    let of_these = |checks: &&DeclaredChecks| {
        checks.parts.len() <= parts.len()
            && parts.iter().all(|&part| checks.parts.contains(part))
            && checks
                .parts
                .iter()
                .all(|part| parts.contains(&part.as_str()))
    };
    let was = (there.iter().filter(of_these)).find(|was| was.failed.contains(&told.message))?;
    let is = (here.iter().filter(of_these)).find(|is| is.helper == was.helper);
    if is.is_some_and(|is| is.held.contains(&told.message)) {
        return None;
    }
    let asked = was.times(&told.message);
    let times = is.map_or(0, |is| is.times(&told.message));
    (times < asked).then(|| NotMade {
        helper: was.helper.clone(),
        times,
        asked,
    })
}
