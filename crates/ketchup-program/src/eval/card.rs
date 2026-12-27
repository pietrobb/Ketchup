//! What a part is called for people and what it is for: `describe()`. Kept beside the
//! part's name, which stays its identity, under attribute keys with a namespace, so they
//! reach neither the cut list nor the hardware list.
use super::*;
use crate::model::{CARD_NAMESPACE, CARD_NOTE, CARD_TITLE};

/// The longest note a `.ketchup-view` package takes.
const MAX_NOTE_BYTES: usize = 65_536;

/// The name of an attribute a program gives a part. Those of the card are written by
/// `describe()` alone, which checks them.
pub(super) fn attribute_name(key: Value<'_>) -> anyhow::Result<String> {
    let Some(key) = key.unpack_str() else {
        anyhow::bail!("attribute names must be strings, got {}", key.get_type());
    };
    if key.starts_with(CARD_NAMESPACE) {
        anyhow::bail!(
            "attribute {key:?}: names starting with {CARD_NAMESPACE:?} are kept for describe(part, title=, note=)"
        );
    }
    Ok(key.to_owned())
}

#[starlark_module]
pub(super) fn builtins(builder: &mut GlobalsBuilder) {
    /// Gives a part a readable `title` and a `note` saying what it is for, shown when it
    /// is selected and in the Viewer. The part's name, its identity, does not change; what
    /// is not given stays as it was, and a copy made afterwards carries both. A body
    /// described before `subtract()` or `union()` is shown when a face it left is clicked.
    fn describe<'v>(
        #[starlark(require = pos)] part: Value<'v>,
        #[starlark(require = named)] title: Option<Value<'v>>,
        #[starlark(require = named)] note: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let name = part_name(part, eval.heap())?;
        let title = owned_text(title, "describe() title")?;
        let note = owned_text(note, "describe() note")?.map(|note| note.trim().to_owned());
        if title.is_none() && note.is_none() {
            anyhow::bail!("describe({name:?}): give title=, note= or both");
        }
        if let Some(title) = &title {
            check_name("describe() title", title)?;
        }
        if let Some(note) = &note
            && (note.is_empty() || note.len() > MAX_NOTE_BYTES || note.contains('\0'))
        {
            anyhow::bail!("describe({name:?}): note must be 1-{MAX_NOTE_BYTES} bytes of text");
        }
        let state = state(eval)?;
        with_part(&state, &name, |part| {
            for (key, text) in [(CARD_TITLE, title), (CARD_NOTE, note)] {
                if let Some(text) = text {
                    crate::execution_budget::hold_outside(text.len(), "describe()")?;
                    part.attributes.insert(key.to_owned(), text);
                }
            }
            Ok(())
        })?;
        Ok(NoneType)
    }
}
