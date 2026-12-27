//! Renames a group in the program that makes it.
use crate::program_part_change::{RewrittenProgram, with_edits};
use crate::program_part_edit::refused;
use crate::rule_program::evaluate;
use ketchup_model::document::{GroupId, RuleProgramSource, Snapshot};
use ketchup_program::Evaluated;
use ketchup_program::source_edit::{quote, string_literals};
use ketchup_rejection::Rejection;
use std::borrow::Cow;

/// `source` with the group `id` of `snapshot` named `new`. `current` is the evaluation of
/// `source` when the caller holds it. `None` when the program does not make the group.
///
/// # Errors
/// A name that is taken, or a program where the group's name is not written as it reads,
/// or stands for something else too.
pub fn rename_group_in_program(
    source: &RuleProgramSource,
    current: Option<&Evaluated>,
    snapshot: &Snapshot,
    id: GroupId,
    new: &str,
) -> Result<Option<RewrittenProgram>, Rejection> {
    let evaluated = match current {
        Some(current) => Cow::Borrowed(current),
        None => Cow::Owned(evaluate(source).map_err(|error| error.rejection())?),
    };
    let model = &evaluated.model;
    let Some(name) = (snapshot.group(id))
        .map(|group| group.name())
        .filter(|name| model.groups.iter().any(|group| group.name == *name))
    else {
        return Ok(None);
    };
    let taken = (model.parts.iter().chain(&model.tools)).any(|part| part.name == new)
        || snapshot.groups().any(|group| group.name() == new);
    if taken {
        let reason = format!("{} is already in use; choose another name", quote(new));
        return Err(refused("program_group_name_taken", reason).rejection());
    }
    let mut expected = model.clone();
    for group in &mut expected.groups {
        for text in (group.members.iter_mut()).chain([&mut group.name]) {
            if text == name {
                new.clone_into(text);
            }
        }
    }
    let edits = string_literals(&source.file_name, &source.source, name)
        .into_iter()
        .map(|(bytes, _)| (bytes, quote(new)))
        .collect();
    let renamed = with_edits(source, edits);
    // A program that stops at the new name reads the literal as something else.
    if let Ok(evaluated) = evaluate(&renamed)
        && evaluated.model == expected
    {
        return Ok(Some(RewrittenProgram {
            source: renamed,
            evaluated,
        }));
    }
    let reason = format!(
        "the program puts the name of group {} together or uses it for something else too; change it in the program",
        quote(name)
    );
    Err(refused("program_group_computed_name", reason).rejection())
}
