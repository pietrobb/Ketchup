//! What a part is called for people and what it is for: `describe()`. Kept beside the
//! part's name, which stays its identity, under attribute keys with a namespace, so they
//! reach neither the cut list nor the hardware list.
use super::*;
use crate::model::{CARD_NAMESPACE, CARD_NOTE, CARD_TITLE, CARD_WHOLE, operation_card};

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

/// What `hole()`, `pocket()` and `cut()` return: the operation `id` of `part`.
pub(super) fn operation_ref<'v>(heap: &'v Heap, part: &str, id: String) -> Value<'v> {
    heap.alloc(AllocStruct([
        ("part", heap.alloc(part)),
        ("id", heap.alloc(id)),
    ]))
}

/// The part `describe()` is given, with the operation when it is given one of its.
fn described<'v>(value: Value<'v>, heap: &'v Heap) -> anyhow::Result<(String, Option<String>)> {
    let field = |name: &str| {
        let field = value.get_attr(name, heap).ok().flatten()?;
        field.unpack_str().map(ToOwned::to_owned)
    };
    match (field("part"), field("id")) {
        (Some(part), Some(id)) => Ok((part, Some(id))),
        _ => Ok((part_name(value, heap)?, None)),
    }
}

#[starlark_module]
pub(super) fn builtins(builder: &mut GlobalsBuilder) {
    /// Gives a part a readable `title` and a `note` saying what it is for, shown when it
    /// is selected and in the Viewer. The part's name, its identity, does not change; what
    /// is not given stays as it was, and a copy made afterwards carries both. A body
    /// described before `subtract()` or `union()` is shown when a face it left is clicked,
    /// and so is what is said of the value `hole()`, `pocket()` or `cut()` returned.
    /// `whole=True` says that what was cut out of the part and joined to it so far is the part
    /// itself, as the shank of a bolt: a click there shows the part alone.
    fn describe<'v>(
        #[starlark(require = pos)] part: Value<'v>,
        #[starlark(require = named)] title: Option<Value<'v>>,
        #[starlark(require = named)] note: Option<Value<'v>>,
        #[starlark(require = named, default = false)] whole: bool,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let (name, operation) = described(part, eval.heap())?;
        let title = owned_text(title, "describe() title")?;
        let note = owned_text(note, "describe() note")?.map(|note| note.trim().to_owned());
        if title.is_none() && note.is_none() && !whole {
            anyhow::bail!("describe({name:?}): give title=, note= or both, or whole=True");
        }
        if let (true, Some(id)) = (whole, &operation) {
            anyhow::bail!(
                "describe(): whole=True is said of a part, not of its operation {id:?}; give the part {name:?}"
            );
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
            if let Some(id) = &operation
                && !part.operations.iter().any(|made| made.name() == id)
            {
                anyhow::bail!("describe(): {name:?} has no operation {id:?}");
            }
            for (key, text) in [(CARD_TITLE, title), (CARD_NOTE, note)] {
                if let Some(text) = text {
                    crate::execution_budget::hold_outside(text.len(), "describe()")?;
                    let key = match &operation {
                        Some(id) => operation_card(key, id),
                        None => key.to_owned(),
                    };
                    part.attributes.insert(key, text);
                }
            }
            if whole {
                let made = (part.operations.iter())
                    .map(|made| (operation_card(CARD_WHOLE, made.name()), "true".to_owned()))
                    .collect::<Vec<_>>();
                part.attributes.extend(made);
            }
            Ok(())
        })?;
        Ok(NoneType)
    }
}
