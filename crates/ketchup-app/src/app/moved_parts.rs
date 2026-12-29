//! A part put into a component, or left where it was when the component was taken apart, is the
//! same part under another path: what is said of it and what was typed for it go with it.
use super::copy_selection::same_place;
use crate::*;

/// `path` with `from`, which it is or lies in, replaced by `to`.
pub(super) fn rebased(
    path: &InstancePath,
    from: &InstancePath,
    to: &InstancePath,
) -> Option<InstancePath> {
    let deeper = from
        .is_prefix_of(path)
        .then(|| &path.steps()[from.steps().len()..])?;
    Some((deeper.iter()).fold(to.clone(), |path, step| path.with_step(*step)))
}

/// What an edit from `before` put into a component or out of one, whole: the path in `after` by
/// the one before. Such a part keeps its solid, its name and its place in the world, and the
/// path it had is gone; of two that are alike in all of it neither is told.
pub(super) fn moved_parts(
    before: &Snapshot,
    after: &Snapshot,
) -> BTreeMap<InstancePath, InstancePath> {
    let loses_a_part = |from: &Snapshot, to: &Snapshot| {
        (from.occurrences()).any(|part| to.occurrence(part.id()).is_none())
    };
    if !loses_a_part(before, after) || !loses_a_part(after, before) {
        return BTreeMap::new();
    }
    let only_in = |from: &Snapshot, other: &Snapshot| {
        let mut parts = BTreeMap::<(DefinitionId, String), Vec<(InstancePath, Transform)>>::new();
        for part in from.scene_query() {
            if other.resolve_instance_path(&part.instance_path).is_err() {
                parts
                    .entry((part.definition_id, part.occurrence_name))
                    .or_default()
                    .push((part.instance_path, part.transform));
            }
        }
        parts
    };
    let (gone, made) = (only_in(before, after), only_in(after, before));
    let mut moved = BTreeMap::new();
    for (kind, gone) in &gone {
        let made = made.get(kind).map_or(&[][..], Vec::as_slice);
        for (from, place) in gone {
            let alike = gone.iter().filter(|(_, at)| same_place(*place, *at));
            let mut there = made.iter().filter(|(_, at)| same_place(*place, *at));
            if let (1, Some((to, _)), None) = (alike.count(), there.next(), there.next()) {
                let (from, to) = whole(before, from, after, to);
                moved.insert(from, to);
            }
        }
    }
    moved
}

/// The outermost object that went from `from` to `to` with the part they lead to.
fn whole(
    before: &Snapshot,
    from: &InstancePath,
    after: &Snapshot,
    to: &InstancePath,
) -> (InstancePath, InstancePath) {
    let of_one_shape = |from: &InstancePath, to: &InstancePath| {
        let was = before.resolve_instance_path(from);
        let is = after.resolve_instance_path(to);
        // A path that ends in a group leads to no object.
        was.is_ok_and(|was| is.is_ok_and(|is| was.definition_id == is.definition_id))
    };
    let same_steps = (from.steps().iter().rev())
        .zip(to.steps().iter().rev())
        .take_while(|(from, to)| from == to)
        .count();
    let around = from.prefixes().rev().zip(to.prefixes().rev());
    (around.take(same_steps + 1))
        .filter(|(from, to)| of_one_shape(from, to))
        .last()
        .unwrap_or_else(|| (from.clone(), to.clone()))
}
