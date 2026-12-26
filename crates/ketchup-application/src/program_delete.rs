//! Deletes whole groups and parts from the program that makes them: the lines that make
//! only what goes are taken out, and the lines that stay no longer name it.
use crate::copies::{CopyRoots, CopySource};
use crate::program_group_copy::ProgramRoots;
use crate::program_part_change::{RewrittenProgram, changed_parts, with_edits};
use crate::program_part_edit::refused;
use crate::rule_program::evaluate;
use ketchup_model::document::{RuleProgramSource, Snapshot};
use ketchup_program::source_edit::quote;
use ketchup_program::source_statements::{Named, Statement, top_level_statements};
use ketchup_program::{Evaluated, ProgramModel, SourceLines};
use ketchup_rejection::Rejection;
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::ops::Range;

/// `source` without `roots` and everything in them, which lie in `snapshot`. `current` is
/// the evaluation of `source` when the caller holds it.
///
/// # Errors
/// Why the program cannot lose them alone: a loop that makes other parts too, a part another
/// line is made from, or nothing left. The caller then deletes them in the document.
pub fn delete_in_program(
    source: &RuleProgramSource,
    current: Option<&Evaluated>,
    snapshot: &Snapshot,
    roots: CopyRoots,
) -> Result<RewrittenProgram, Rejection> {
    let deleted = CopySource::new(snapshot, roots)?;
    let evaluated = match current {
        Some(current) => Cow::Borrowed(current),
        None => Cow::Owned(evaluate(source).map_err(|error| error.rejection())?),
    };
    let owned = ProgramRoots::of(&evaluated.model, &deleted)
        .ok_or_else(|| not_alone("the program does not make all of it".to_owned()))?;
    let statements = top_level_statements(&source.file_name, &source.source)
        .ok_or_else(|| not_alone("the program does not parse".to_owned()))?;
    let without = |texts| {
        let mut removal = Removal {
            evaluated: &evaluated,
            names: &owned.members,
            texts,
            statements: &statements,
            removed: BTreeSet::new(),
            variables: BTreeSet::new(),
        };
        removal.find()?;
        let rewritten = with_edits(source, removal.edits()?);
        let after = evaluate(&rewritten).map_err(|error| error.rejection())?;
        if after.model.parts.is_empty() && after.model.instances.is_empty() {
            return Err(not_alone("nothing of the program is left".to_owned()));
        }
        match difference(&evaluated.model, &after.model, &owned.members) {
            Some(difference) => Err(not_alone(difference)),
            None => Ok(RewrittenProgram {
                source: rewritten,
                evaluated: after,
            }),
        }
    };
    // A text that reads as a deleted part may name it, as in `tag("door", "oak")`, or a
    // material or a tag of that name; only the model that is made tells.
    without(false).or_else(|error| without(true).map_err(|other| other.caused_by(error)))
}

fn not_alone(reason: String) -> Rejection {
    refused("program_delete_not_alone", reason).rejection()
}

/// The statements that go with the deleted parts and groups.
struct Removal<'a> {
    evaluated: &'a Evaluated,
    /// The deleted parts and groups.
    names: &'a BTreeSet<String>,
    /// Whether a text that reads as one of `names` alone is taken for it.
    texts: bool,
    statements: &'a [Statement],
    /// The statements that go, by their place in `statements`.
    removed: BTreeSet<usize>,
    /// The variables only they give a value.
    variables: BTreeSet<&'a str>,
}

impl Removal<'_> {
    /// Finds the statements that make only what is deleted, then those that name it, until
    /// no other names what they gave a value.
    fn find(&mut self) -> Result<(), Rejection> {
        loop {
            let mut found = Vec::new();
            for (index, statement) in self.statements.iter().enumerate() {
                if !self.removed.contains(&index) && self.goes(statement)? {
                    found.push(index);
                }
            }
            if found.is_empty() {
                return Ok(());
            }
            self.removed.extend(found);
            let (mut only_removed, mut kept) = (BTreeSet::new(), BTreeSet::new());
            for (index, statement) in self.statements.iter().enumerate() {
                let bound = statement.binds.iter().map(String::as_str);
                if self.removed.contains(&index) {
                    only_removed.extend(bound);
                } else {
                    kept.extend(bound);
                }
            }
            self.variables = &only_removed - &kept;
        }
    }

    fn goes(&self, statement: &Statement) -> Result<bool, Rejection> {
        let line = statement.lines.start();
        let (gone, kept) = self.makes(statement);
        let of_kept_parts =
            |name: &str| not_alone(format!("line {line} is of part {} too", quote(name)));
        let reads = statement.reads.iter().any(|named| match named {
            Named::Variable(name) => self.variables.contains(name.as_str()),
            Named::Text(_) => (self.texts || gone.is_some()) && self.names_deleted(named),
        });
        let emptied = statement.lists.iter().any(|list| {
            let mut elements = list.elements.iter().peekable();
            elements.peek().is_some()
                && elements.all(|(_, named)| {
                    named
                        .as_ref()
                        .is_some_and(|named| self.names_deleted(named))
                })
        });
        let goes = match (gone, kept) {
            (Some(_), None) => true,
            // A joint of a deleted part with one that stays.
            (Some(_), Some(_)) if reads => true,
            (Some(_), Some(kept)) if !self.is_listed(statement) => {
                return Err(of_kept_parts(kept));
            }
            (None, Some(kept)) if reads || emptied => return Err(of_kept_parts(kept)),
            (_, Some(_)) => false,
            (None, None) => reads || emptied,
        };
        if goes && statement.conditional {
            return Err(not_alone(format!("line {line} is a condition")));
        }
        Ok(goes)
    }

    /// Whether a list of `statement` names something deleted.
    fn is_listed(&self, statement: &Statement) -> bool {
        let mut elements = statement.lists.iter().flat_map(|list| &list.elements);
        elements.any(|(_, named)| {
            named
                .as_ref()
                .is_some_and(|named| self.names_deleted(named))
        })
    }

    fn names_deleted(&self, named: &Named) -> bool {
        match named {
            Named::Variable(name) => self.variables.contains(name.as_str()),
            Named::Text(text) => self.names.contains(text),
        }
    }

    /// A deleted part and one that stays that `statement` makes or changes.
    fn makes(&self, statement: &Statement) -> (Option<&str>, Option<&str>) {
        let within = |lines: &SourceLines| {
            statement.lines.contains(&lines.first) && statement.lines.contains(&lines.last)
        };
        let (mut gone, mut kept) = (None, None);
        for (part, recorded) in &self.evaluated.part_sources {
            // The lines that made a copy's source are not its own.
            let inherited = self.evaluated.inherited_sources.get(part);
            let own = recorded.iter().any(|lines| {
                within(lines) && !inherited.is_some_and(|lines_of| lines_of.contains(lines))
            });
            if own && self.names.contains(part) {
                gone = Some(part.as_str());
            } else if own {
                kept = Some(part.as_str());
            }
        }
        (gone, kept)
    }

    fn edits(&self) -> Result<Vec<(Range<usize>, String)>, Rejection> {
        let mut edits = Vec::new();
        for (index, statement) in self.statements.iter().enumerate() {
            if self.removed.contains(&index) {
                let bytes = statement.bytes.clone().ok_or_else(|| {
                    let line = statement.lines.start();
                    not_alone(format!("line {line} holds another value"))
                })?;
                edits.push(bytes);
                continue;
            }
            for list in &statement.lists {
                edits.extend(list.without(|named| self.names_deleted(named)));
            }
        }
        Ok(edits
            .into_iter()
            .map(|bytes| (bytes, String::new()))
            .collect())
    }
}

/// What `after` makes otherwise than `before` without `deleted`. Joints of deleted parts and
/// tool bodies only they were cut with go too.
fn difference(
    before: &ProgramModel,
    after: &ProgramModel,
    deleted: &BTreeSet<String>,
) -> Option<String> {
    let mut expected = before.clone();
    expected.parts.retain(|part| !deleted.contains(&part.name));
    expected
        .groups
        .retain(|group| !deleted.contains(&group.name));
    for group in &mut expected.groups {
        group.members.retain(|member| !deleted.contains(member));
    }
    expected
        .continuations
        .retain(|name, _| !deleted.contains(name));
    expected
        .joints
        .retain(|joint| !joint.parts.iter().any(|part| deleted.contains(part)));
    expected.tools.retain(|tool| {
        let left = after.tools.iter().any(|other| other.name == tool.name);
        left || !tool_is_only_of(before, &tool.name, deleted)
    });
    if expected == *after {
        return None;
    }
    Some(
        changed_parts(&expected, after, None)
            .unwrap_or_else(|| "what it declares besides parts changed".to_owned()),
    )
}

/// Whether only `deleted` parts of `model` were cut with the tool body `tool`.
fn tool_is_only_of(model: &ProgramModel, tool: &str, deleted: &BTreeSet<String>) -> bool {
    let kept = model
        .parts
        .iter()
        .filter(|part| !deleted.contains(&part.name));
    !kept
        .flat_map(ketchup_program::model::Part::booleans)
        .any(|boolean| boolean.tool.name == tool)
}
