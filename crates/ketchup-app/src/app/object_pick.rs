//! What a click means: the outermost group, the component or the part under the pointer,
//! seen from the open group or component.

use crate::transform_operation::resolved;
use crate::*;

/// One object of the open context.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum PickedObject {
    Group(GroupId),
    /// A component with all its parts, or a part on its own.
    Occurrence(InstancePath),
    /// A group inside a component; the path ends in it.
    LocalGroup(InstancePath),
}

impl PickedObject {
    /// Whether the object is the one part or component at `path`, with nothing around it.
    pub(crate) fn is_part(&self, path: &InstancePath) -> bool {
        matches!(self, Self::Occurrence(object) if object == path)
    }
}

/// Every visible part below the open context: what is painted as reachable, picked,
/// hovered and caught by a window. A component is there with its parts.
pub(crate) type PickReach = Arc<BTreeSet<InstancePath>>;

/// The reach last asked for and what it was read from.
pub(crate) struct PickReachCache {
    document_id: DocumentId,
    revision_id: u64,
    canonical_digest: String,
    contexts: Vec<EditContext>,
    reach: PickReach,
}

/// An object and its world box, measured in the projection that keeps it.
pub(crate) type ObjectBox = (PickedObject, Option<[Vec3; 2]>);

/// The parts of the document a command takes with the selection: the loose ones and all of
/// the selected groups, those a layer or Hide keeps out of sight too.
pub(crate) struct SelectedParts {
    /// Empty when a part inside a component is selected.
    pub(crate) ids: BTreeSet<OccurrenceId>,
    /// How many of the selected parts the document does not show.
    pub(crate) hidden: usize,
}

/// The [`SelectedParts`] last asked for and what they were read from.
pub(crate) struct SelectedPartsCache {
    document_id: DocumentId,
    revision_id: u64,
    canonical_digest: String,
    groups: BTreeSet<GroupId>,
    paths: BTreeSet<InstancePath>,
    parts: Arc<SelectedParts>,
}

#[cfg(test)]
thread_local! {
    /// How many times this thread went through the parts of the document for the selection.
    pub(crate) static SELECTED_PARTS_READ: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

/// The object of the innermost of `contexts` that holds the part at `leaf`; `None` when
/// the part is outside it. Groups that are only logical are seen through.
pub(crate) fn object_at(
    snapshot: &Snapshot,
    contexts: &[EditContext],
    leaf: &InstancePath,
) -> Option<PickedObject> {
    if let Some(EditContext::Definition { instance_path, .. }) = contexts.last() {
        if leaf == instance_path {
            return Some(PickedObject::Occurrence(leaf.clone()));
        }
        if !instance_path.is_prefix_of(leaf) {
            return None;
        }
        let object = leaf.prefixes().nth(instance_path.steps().len() + 1)?;
        return Some(match object.steps().last()? {
            InstancePathStep::Group(_) => PickedObject::LocalGroup(object),
            InstancePathStep::Occurrence(_) => PickedObject::Occurrence(object),
        });
    }
    let root = snapshot.occurrence(leaf.root_occurrence())?;
    let lineage = (root.parent()).map_or_else(Vec::new, |parent| snapshot.group_lineage(parent));
    Some(outermost_closed(snapshot, contexts, &lineage)?.map_or_else(
        || PickedObject::Occurrence(InstancePath::root(root.id())),
        PickedObject::Group,
    ))
}

/// The outermost group of `lineage`, named from the innermost out, that lies in the open
/// group and is more than logical; `None` outside when the open group is not in it.
fn outermost_closed(
    snapshot: &Snapshot,
    contexts: &[EditContext],
    lineage: &[GroupId],
) -> Option<Option<GroupId>> {
    let below = match contexts.last() {
        Some(EditContext::Group(open)) => &lineage[..lineage.iter().position(|id| id == open)?],
        _ => lineage,
    };
    let closed = |id: &&GroupId| snapshot.group(**id).is_some_and(|group| !group.logical());
    Some(below.iter().rev().find(closed).copied())
}

/// The object of the innermost of `contexts` that holds the group `id`, which is itself
/// when nothing closed lies around it.
pub(crate) fn object_of_group(
    snapshot: &Snapshot,
    contexts: &[EditContext],
    id: GroupId,
) -> Option<PickedObject> {
    let lineage = snapshot.group_lineage(id);
    let closed = outermost_closed(snapshot, contexts, &lineage)?;
    Some(PickedObject::Group(closed.unwrap_or(id)))
}

/// Whether one of `groups` holds what lies right in the group `parent`.
pub(crate) fn lies_in(
    snapshot: &Snapshot,
    groups: &BTreeSet<GroupId>,
    parent: Option<GroupId>,
) -> bool {
    !groups.is_empty()
        && std::iter::successors(parent, |id| snapshot.group(*id)?.parent())
            .any(|id| groups.contains(&id))
}

/// The context opening `object` adds.
fn context_of(snapshot: &Snapshot, object: &PickedObject) -> Option<EditContext> {
    Some(match object {
        PickedObject::Group(id) => EditContext::Group(snapshot.group(*id)?.id()),
        PickedObject::Occurrence(path) | PickedObject::LocalGroup(path) => {
            EditContext::Definition {
                definition_id: resolved(snapshot, path)?.definition_id,
                instance_path: path.clone(),
            }
        }
    })
}

/// The contexts from the whole model down to the open group `id`: each group around it
/// and `id` itself. Only `id` may be a logical group.
pub(crate) fn contexts_to_group(snapshot: &Snapshot, id: GroupId) -> Vec<EditContext> {
    let logical = |id| snapshot.group(id).is_none_or(Group::logical);
    let lineage = snapshot.group_lineage(id).into_iter().rev();
    lineage
        .filter(|group| *group == id || !logical(*group))
        .map(EditContext::Group)
        .collect()
}

/// The contexts in which a click picks the part at `leaf` itself, from the whole model.
pub(crate) fn contexts_to_part(
    snapshot: &Snapshot,
    leaf: &InstancePath,
) -> Option<Vec<EditContext>> {
    let mut contexts = Vec::new();
    loop {
        match object_at(snapshot, &contexts, leaf)? {
            object if object.is_part(leaf) => return Some(contexts),
            object => contexts.push(context_of(snapshot, &object)?),
        }
    }
}

/// The groups of `groups` no other of them holds.
fn outermost(snapshot: &Snapshot, groups: &BTreeSet<GroupId>) -> BTreeSet<GroupId> {
    let free = |id: &&GroupId| {
        let group = snapshot.group(**id);
        group.is_some_and(|group| !lies_in(snapshot, groups, group.parent()))
    };
    groups.iter().filter(free).copied().collect()
}

/// The parts of the document `groups` hold, at any depth.
pub(crate) fn group_parts<'a>(
    snapshot: &'a Snapshot,
    groups: &'a BTreeSet<GroupId>,
) -> impl Iterator<Item = &'a Occurrence> {
    snapshot
        .occurrences()
        .filter(|part| lies_in(snapshot, groups, part.parent()))
}

impl KetchupApp {
    /// The groups selected as wholes.
    #[must_use]
    pub fn selected_groups(&self) -> BTreeSet<GroupId> {
        self.selection.groups.clone()
    }

    /// The parts and components selected, those of the selected groups among them.
    #[must_use]
    pub fn selected_paths(&self) -> BTreeSet<InstancePath> {
        self.selected_instance_paths()
    }

    /// Every part a tool that takes objects paints as selected: those of a component too.
    #[must_use]
    pub fn lit_paths(&self) -> BTreeSet<InstancePath> {
        let reach = self.pick_reach(&self.document.current());
        (reach.iter())
            .filter(|path| self.tool_takes_objects() && self.selection.contains(path))
            .cloned()
            .collect()
    }

    /// Every part drawn moved while a transform is under way.
    #[must_use]
    pub fn previewed_paths(&self) -> BTreeSet<InstancePath> {
        self.preview_transform_overrides().into_keys().collect()
    }

    /// The [`PickReach`] of the open context in `snapshot`.
    pub(crate) fn pick_reach(&self, snapshot: &Snapshot) -> PickReach {
        let contexts = &self.selection.edit_context;
        let canonical_digest = snapshot.canonical_digest();
        if let Some(cache) = self.hover.reach.borrow().as_ref().filter(|cache| {
            cache.document_id == snapshot.document_id()
                && cache.revision_id == snapshot.revision_id()
                && cache.canonical_digest == canonical_digest
                && cache.contexts == *contexts
        }) {
            return cache.reach.clone();
        }
        let reach: PickReach = Arc::new(
            snapshot
                .scene_query()
                .into_iter()
                .filter(|part| part.visible && self.lies_in_open(snapshot, &part.instance_path))
                .map(|part| part.instance_path)
                .collect(),
        );
        self.hover.reach.replace(Some(PickReachCache {
            document_id: snapshot.document_id(),
            revision_id: snapshot.revision_id(),
            canonical_digest,
            contexts: contexts.clone(),
            reach: reach.clone(),
        }));
        reach
    }

    /// Whether the part at `path` of `snapshot` lies in the open group or component, seen or
    /// hidden.
    pub(crate) fn lies_in_open(&self, snapshot: &Snapshot, path: &InstancePath) -> bool {
        match self.selection.edit_context.last() {
            None => true,
            Some(EditContext::Group(id)) => snapshot.group_holds(*id, path.root_occurrence()),
            Some(EditContext::Definition { instance_path, .. }) => instance_path.is_prefix_of(path),
        }
    }

    /// The [`SelectedParts`], read again only after the document or the selection changed:
    /// the status line and the tool rail ask every frame.
    pub(crate) fn selected_parts(&self) -> Arc<SelectedParts> {
        let snapshot = self.document.current();
        let canonical_digest = snapshot.canonical_digest();
        let paths = self.selected_instance_paths();
        if let Some(cache) = self.hover.selected_parts.borrow().as_ref().filter(|cache| {
            cache.document_id == snapshot.document_id()
                && cache.revision_id == snapshot.revision_id()
                && cache.canonical_digest == canonical_digest
                && cache.groups == self.selection.groups
                && cache.paths == paths
        }) {
            return cache.parts.clone();
        }
        #[cfg(test)]
        SELECTED_PARTS_READ.with(|read| read.set(read.get() + 1));
        let mut ids: BTreeSet<_> = paths.iter().map(InstancePath::root_occurrence).collect();
        ids.extend(group_parts(&snapshot, &self.selection.groups).map(Occurrence::id));
        let is_hidden =
            |id: &&OccurrenceId| snapshot.occurrence_effectively_visible(**id) == Some(false);
        let hidden = ids.iter().filter(is_hidden).count();
        if !paths.iter().all(InstancePath::is_root) {
            ids.clear();
        }
        let parts = Arc::new(SelectedParts { ids, hidden });
        self.hover.selected_parts.replace(Some(SelectedPartsCache {
            document_id: snapshot.document_id(),
            revision_id: snapshot.revision_id(),
            canonical_digest,
            groups: self.selection.groups.clone(),
            paths,
            parts: parts.clone(),
        }));
        parts
    }

    /// Whether the part at `path` is one a command of the open context can take by itself:
    /// a visible part or component of the document, or of the open component.
    pub(crate) fn occurrence_in_active_context(&self, path: &InstancePath) -> bool {
        self.is_direct_member(&self.document.current(), path) && self.part_is_reached(path)
    }

    /// Whether the part at `path` of `snapshot`, seen or hidden, is a part or component of
    /// the open context and not one inside a component of it.
    pub(crate) fn is_direct_member(&self, snapshot: &Snapshot, path: &InstancePath) -> bool {
        let direct = match self.selection.edit_context.last() {
            Some(EditContext::Definition { instance_path, .. }) => {
                let steps = path.steps().iter().skip(instance_path.steps().len());
                steps
                    .filter(|step| matches!(step, InstancePathStep::Occurrence(_)))
                    .count()
                    <= 1
            }
            _ => path.is_root(),
        };
        direct && self.lies_in_open(snapshot, path)
    }

    /// Whether the part at `path` lies in the open context, in whatever object of it.
    pub(crate) fn part_is_reached(&self, path: &InstancePath) -> bool {
        self.pick_reach(&self.document.current()).contains(path)
    }

    /// Whether the part at `path` is an object of the open context itself, with no closed
    /// group or component around it.
    pub(crate) fn is_own_object(&self, path: &InstancePath) -> bool {
        self.object_of(path)
            .is_some_and(|object| object.is_part(path))
    }

    /// The component `hit` lies in, named by the face that was hit; `hit` for anything else.
    pub(crate) fn grabbed_object(&self, hit: &SelectionId) -> SelectionId {
        let snapshot = self.document.current();
        match self.object_of(&hit.instance_path) {
            Some(PickedObject::Occurrence(instance_path)) if instance_path != hit.instance_path => {
                let definition_id = snapshot
                    .resolve_instance_path(&instance_path)
                    .map_or(hit.definition_id, |part| part.definition_id);
                SelectionId {
                    definition_id,
                    instance_path,
                    element: hit.element.clone(),
                }
            }
            _ => hit.clone(),
        }
    }

    /// Keeps what a transform moved selected, with the face or part that was grabbed, and
    /// names it for a corrected value. `None` for an underlay: a value typed after it
    /// starts a new move.
    pub(crate) fn reselect_moved(
        &mut self,
        target: TransformTarget,
        grabbed: &SelectionId,
    ) -> Option<CorrectionSelection> {
        let TransformTarget::Objects(objects) = target else {
            return None;
        };
        let clicked = self.selection.clicked.take();
        if objects.occurrences.contains(&grabbed.instance_path) {
            self.selection.select_exact(grabbed.clone(), false);
        } else {
            self.selection.clear();
        }
        let loose = objects.occurrences.iter().cloned();
        self.selection.occurrences.extend(loose);
        if !objects.groups.is_empty() {
            self.set_selected_groups(&objects.groups);
        }
        self.selection.clicked = clicked.map(|(part, _)| (part, None));
        Some(CorrectionSelection {
            objects,
            primary_occurrence_id: None,
        })
    }

    /// The object of the open context the part at `leaf` belongs to.
    pub(crate) fn object_of(&self, leaf: &InstancePath) -> Option<PickedObject> {
        object_at(&self.document.current(), &self.selection.edit_context, leaf)
    }

    /// The parts of the open component that lie in its group at `path`.
    pub(crate) fn local_group_parts(&self, path: &InstancePath) -> BTreeSet<InstancePath> {
        self.pick_reach(&self.document.current())
            .iter()
            .filter(|part| path.is_prefix_of(part) && self.occurrence_in_active_context(part))
            .cloned()
            .collect()
    }

    /// What is selected, for a command that takes objects: the groups and what is loose
    /// beside them.
    pub(crate) fn selected_objects(&self) -> ObjectSet {
        let mut occurrences = self.selection.loose();
        if let Some(primary) = &self.selection.primary {
            occurrences.insert(primary.instance_path.clone());
        }
        ObjectSet {
            groups: self.selection.groups.clone(),
            occurrences,
        }
    }

    /// Whether every one of `objects` can move in the open context. A part whose own shape
    /// is open cannot: there it is what its features are placed in.
    pub(crate) fn objects_move_in_context(&self, objects: &ObjectSet) -> bool {
        match self.selection.edit_context.last() {
            Some(EditContext::Definition { instance_path, .. }) => {
                objects.groups.is_empty()
                    && objects.occurrences.iter().all(|path| {
                        path != instance_path && self.occurrence_in_active_context(path)
                    })
            }
            _ => objects.occurrences.iter().all(InstancePath::is_root),
        }
    }

    /// Every object of the open context.
    pub(crate) fn context_objects(&self) -> BTreeSet<PickedObject> {
        let reach = self.pick_reach(&self.document.current());
        let open = self.selection.edit_context.last();
        let mut objects: BTreeSet<_> = reach
            .iter()
            .filter_map(|leaf| self.object_of(leaf))
            .collect();
        // The open component is no object of its own, unless it is a plain part.
        if objects.len() > 1
            && let Some(EditContext::Definition { instance_path, .. }) = open
        {
            objects.remove(&PickedObject::Occurrence(instance_path.clone()));
        }
        objects
    }

    /// Whether `object` is selected as a whole.
    pub(crate) fn object_is_selected(&self, object: &PickedObject) -> bool {
        match object {
            PickedObject::Group(id) => self.selection.groups.contains(id),
            PickedObject::Occurrence(path) => self.selection.occurrences.contains(path),
            PickedObject::LocalGroup(path) => {
                let parts = self.local_group_parts(path);
                !parts.is_empty() && parts.is_subset(&self.selection.occurrences)
            }
        }
    }

    /// Makes `groups` the selected groups beside the loose objects selected. Of a group and
    /// one inside it the outer one is selected.
    pub(crate) fn set_selected_groups(&mut self, groups: &BTreeSet<GroupId>) {
        let snapshot = self.document.current();
        let groups = outermost(&snapshot, groups);
        let visible =
            |part: &&Occurrence| snapshot.occurrence_effectively_visible(part.id()) == Some(true);
        let parts = group_parts(&snapshot, &groups)
            .filter(visible)
            .map(|part| InstancePath::root(part.id()))
            .collect();
        self.selection.set_groups(groups, parts);
    }

    /// Which selected groups and loose parts are objects of the open context as it is now.
    /// Others were picked on their own inside a closed group, from the Outliner or by a tool
    /// that takes faces.
    pub(crate) fn selected_whole(&self) -> BTreeSet<PickedObject> {
        let snapshot = self.document.current();
        let contexts = &self.selection.edit_context;
        let groups = self.selection.groups.iter().copied();
        let groups = groups
            .filter(|id| {
                object_of_group(&snapshot, contexts, *id) == Some(PickedObject::Group(*id))
            })
            .map(PickedObject::Group);
        let loose = self.selection.loose().into_iter();
        let loose = loose
            .filter(|path| {
                object_at(&snapshot, contexts, path).is_some_and(|object| object.is_part(path))
            })
            .map(PickedObject::Occurrence);
        groups.chain(loose).collect()
    }

    /// The groups that are selected in `snapshot`, after an edit or Undo. What was an object
    /// of the open context and now lies in a closed group is that group, as a click has it:
    /// Undo of Ungroup brings the group back, that of Group leaves the groups that were
    /// inside. A part picked on its own in a closed group stays so.
    fn groups_after_change(&mut self, snapshot: &Snapshot) -> BTreeSet<GroupId> {
        let contexts = &self.selection.edit_context;
        let gone = |id: &GroupId| snapshot.group(*id).is_none();
        let mut raised: Vec<_> = match self.selection.whole.take() {
            Some((revision, whole)) if revision == snapshot.revision_id() => whole
                .iter()
                .filter_map(|object| match object {
                    PickedObject::Group(id) if !gone(id) => {
                        object_of_group(snapshot, contexts, *id)
                    }
                    PickedObject::Occurrence(path) if self.selection.occurrences.contains(path) => {
                        object_at(snapshot, contexts, path)
                    }
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        if self.selection.groups.iter().any(gone) {
            let freed = self.selection.group_parts().iter();
            raised.extend(freed.filter_map(|path| object_at(snapshot, contexts, path)));
        }
        let mut groups = self.selection.groups.clone();
        groups.extend(raised.into_iter().filter_map(|object| match object {
            PickedObject::Group(id) => Some(id),
            PickedObject::Occurrence(_) | PickedObject::LocalGroup(_) => None,
        }));
        outermost(snapshot, &groups)
    }

    /// Takes the selected groups as `snapshot` has them after an edit or Undo: those it no
    /// longer has are dropped, and parts that came into the others are selected with them.
    /// A part hidden while its group is selected stays selected, so Unhide reaches it.
    pub(crate) fn refresh_selected_groups(&mut self, snapshot: &Snapshot) {
        if let Some((clicked, face)) = &mut self.selection.clicked {
            if snapshot
                .resolve_instance_path(&clicked.instance_path)
                .is_err()
            {
                self.selection.clicked = None;
            } else if face.as_ref().is_some_and(|face| !face.is_current(snapshot)) {
                *face = None;
            }
        }
        let mut groups = self.groups_after_change(snapshot);
        if groups.is_empty() && self.selection.groups.is_empty() {
            return;
        }
        let kept: BTreeSet<_> = group_parts(snapshot, &groups)
            .filter(|part| {
                snapshot.occurrence_effectively_visible(part.id()) == Some(true)
                    || (self.selection.occurrences).contains(&InstancePath::root(part.id()))
            })
            .map(Occurrence::id)
            .collect();
        let open = match self.selection.edit_context.last() {
            Some(EditContext::Group(id)) => Some(*id),
            _ => None,
        };
        groups.retain(|id| {
            self.component_is_closed()
                && open.is_none_or(|open| snapshot.group_lineage(*id)[1..].contains(&open))
                && kept.iter().any(|part| snapshot.group_holds(*id, *part))
        });
        let parts = group_parts(snapshot, &groups)
            .map(Occurrence::id)
            .filter(|id| kept.contains(id))
            .map(InstancePath::root)
            .collect();
        self.selection.refresh_groups(groups, parts);
    }

    /// Selects `objects`, beside what is selected when `add`.
    pub(crate) fn select_objects(
        &mut self,
        objects: impl IntoIterator<Item = PickedObject>,
        add: bool,
    ) {
        self.end_transform_correction();
        if !add {
            self.selection.clear();
        }
        let mut groups = self.selection.groups.clone();
        for object in objects {
            match object {
                PickedObject::Group(id) => {
                    groups.insert(id);
                }
                PickedObject::Occurrence(path) => {
                    self.selection.occurrences.insert(path);
                }
                PickedObject::LocalGroup(path) => {
                    let parts = self.local_group_parts(&path);
                    self.selection.occurrences.extend(parts);
                }
            }
        }
        if !groups.is_empty() {
            // A face goes with parts, not with whole groups.
            self.selection.clear_faces();
            self.set_selected_groups(&groups);
        }
    }

    /// Selects `object` alone, or with `additive` adds it or takes it away. Without one of
    /// its parts a group is no longer selected as a whole, and the others stay selected on
    /// their own. False when a group has no visible part.
    pub(crate) fn select_object(&mut self, object: PickedObject, additive: bool) -> bool {
        if let PickedObject::Group(id) = &object {
            let snapshot = self.document.current();
            let groups = BTreeSet::from([*id]);
            if !group_parts(&snapshot, &groups)
                .any(|part| snapshot.occurrence_effectively_visible(part.id()) == Some(true))
            {
                if let Some(group) = snapshot.group(*id) {
                    self.digest = self.catalog.format(
                        "digest-group-has-no-visible-part",
                        &BTreeMap::from([("name", group.name().to_owned())]),
                    );
                }
                return false;
            }
        }
        if additive && self.object_is_selected(&object) {
            self.end_transform_correction();
            match &object {
                PickedObject::Group(id) => {
                    let mut groups = self.selection.groups.clone();
                    groups.remove(id);
                    self.set_selected_groups(&groups);
                }
                PickedObject::Occurrence(path) => {
                    let snapshot = self.document.current();
                    let root = path.root_occurrence();
                    let mut groups = self.selection.groups.clone();
                    groups.retain(|group| !snapshot.group_holds(*group, root));
                    if groups != self.selection.groups {
                        let selected = self.selection.occurrences.clone();
                        self.set_selected_groups(&groups);
                        self.selection.occurrences.extend(selected);
                    }
                    self.selection.select_path(path.clone(), true);
                }
                PickedObject::LocalGroup(path) => {
                    for part in self.local_group_parts(path) {
                        self.selection.select_path(part, true);
                    }
                }
            }
        } else {
            self.select_objects([object.clone()], additive);
        }
        self.say_selected(&object);
        true
    }

    /// The name shown for `object`.
    pub(crate) fn object_name(&self, object: &PickedObject) -> String {
        let snapshot = self.document.current();
        let name = match object {
            PickedObject::Group(id) => snapshot.group(*id).map(|group| group.name().to_owned()),
            PickedObject::Occurrence(path) => resolved(&snapshot, path)
                .and_then(|part| Some(snapshot.definition(part.definition_id)?.name().to_owned())),
            PickedObject::LocalGroup(path) => context_group(&snapshot, path)
                .and_then(|key| Some(snapshot.local_group(key)?.name().to_owned())),
        };
        // What an edit just took away has no name.
        name.into_iter().collect()
    }

    /// Tells what a click on `object` left selected: the object, or how many parts when it
    /// was taken away.
    pub(crate) fn say_selected(&mut self, object: &PickedObject) {
        let snapshot = self.document.current();
        let (key, count) = match object {
            _ if self.selection_count() == 0 => ("digest-selection-cleared", 0),
            _ if !self.object_is_selected(object) => {
                ("digest-selected-all", self.selection_count())
            }
            PickedObject::Occurrence(path) => {
                let definition = snapshot
                    .resolve_instance_path(path)
                    .map(|part| part.definition_id);
                let count = snapshot
                    .scene_query()
                    .into_iter()
                    .filter(|part| definition.as_ref() == Ok(&part.definition_id))
                    .count();
                ("digest-selected-viewport", count)
            }
            PickedObject::Group(id) => {
                let count = group_parts(&snapshot, &BTreeSet::from([*id])).count();
                ("digest-selected-group", count)
            }
            PickedObject::LocalGroup(path) => {
                ("digest-selected-group", self.local_group_parts(path).len())
            }
        };
        self.digest = self.catalog.format(
            key,
            &BTreeMap::from([
                ("name", self.object_name(object)),
                ("count", count.to_string()),
            ]),
        );
    }

    /// Selects the group `id` alone.
    pub(crate) fn select_group(&mut self, id: GroupId) -> bool {
        self.select_object(PickedObject::Group(id), false)
    }

    /// Selects what a click on `target` picks. The clicked part and face are kept beside a
    /// selected group or component, so a connected AI knows where the user pointed.
    pub(crate) fn select_from_viewport(&mut self, target: Option<SelectionId>, additive: bool) {
        self.select_clicked(target, None, additive);
    }

    /// [`Self::select_from_viewport`] with the exact face clicked, once it is known.
    pub(crate) fn select_clicked(
        &mut self,
        target: Option<SelectionId>,
        face: Option<SnapshotBoundTopologicalSelection>,
        additive: bool,
    ) {
        let Some(target) = target else {
            if !additive {
                self.clear_selection();
            }
            return;
        };
        if let ElementId::Underlay { underlay, segment } = target.element {
            self.pick_underlay_object(underlay, segment, additive);
            return;
        }
        match self.object_of(&target.instance_path) {
            None => {}
            Some(object) if object.is_part(&target.instance_path) => {
                self.select_part_from_viewport(target, additive);
            }
            Some(object) => self.select_clicked_object(object, target, face, additive),
        }
    }

    /// The Select tool pressed at `pointer` on `target`, or on an empty place, which in an
    /// opening of a part is that opening: it picks at once, and a selection window can be drawn
    /// on from there (review 2026-12-23 SE-G2).
    pub(crate) fn press_with_select(
        &mut self,
        target: Option<SelectionId>,
        pointer: Pos2,
        viewport: Rect,
        additive: bool,
    ) {
        // Tab chose what lies further, not what the opening shows.
        let opening = (self.hover.overlap_index == 0)
            .then(|| self.opening_at_screen(pointer, viewport))
            .flatten();
        let through = (target.as_ref().and(opening.as_ref()))
            .and_then(|rim| self.topological_selection_at_screen(pointer, viewport, rim));
        let pressed = target.or(opening).map(|target| {
            let other = self.selection.clone();
            let hit = self.topological_hit_at_screen(pointer, viewport, &target);
            let pointed = (hit.as_ref()).and_then(|(face, point)| Some((face.clone(), (*point)?)));
            self.select_pressed(target, hit.map(|(face, _)| face), additive);
            self.selection.pointed = pointed;
            self.selection.through = through;
            crate::gesture::PressedSelection {
                revision: self.document_revision(),
                other,
                window_drawn: false,
            }
        });
        self.gesture.drag.open(SelectionWindowDrag {
            start: pointer,
            cursor: pointer,
            additive,
            pressed,
        });
    }

    /// Selects `target` under the pointer: a group or component whole, of a part `face`, the
    /// exact face or edge there once it is known.
    fn select_pressed(
        &mut self,
        target: SelectionId,
        face: Option<SnapshotBoundTopologicalSelection>,
        additive: bool,
    ) {
        let part = (self.object_of(&target.instance_path))
            .is_some_and(|object| object.is_part(&target.instance_path));
        if !part {
            self.select_clicked(Some(target), face, additive);
            return;
        }
        let takes_face = !additive
            || self.selection.occurrences.is_empty()
            || !self.selection.topological.is_empty();
        let Some(face) = face.filter(|_| takes_face) else {
            self.select_part_from_viewport(target, additive);
            return;
        };
        self.end_transform_correction();
        let same_part = self
            .selection
            .topological
            .first()
            .is_some_and(|(first, _)| {
                first.definition_id == target.definition_id
                    && first.instance_path == target.instance_path
            });
        if (self.selection).select_topological(target.clone(), face, additive) {
            self.say_selected(&PickedObject::Occurrence(target.instance_path));
        } else if !same_part {
            self.select_part_from_viewport(target, additive);
        }
    }

    /// Selects `object`, clicked on the part and face `target`.
    pub(crate) fn select_clicked_object(
        &mut self,
        object: PickedObject,
        target: SelectionId,
        face: Option<SnapshotBoundTopologicalSelection>,
        additive: bool,
    ) {
        if self.select_object(object.clone(), additive) && self.object_is_selected(&object) {
            self.selection.clicked = Some((target, face));
        }
    }

    /// Before Move, Rotate or Scale: a face tool that worked on one part of a closed group
    /// left that part selected, and what moves is the object. A part chosen by its Outliner
    /// row has no face picked and moves alone.
    pub(crate) fn raise_face_pick_to_object(&mut self) {
        let moves = [ActiveTool::Move, ActiveTool::Rotate, ActiveTool::Scale];
        if !moves.contains(&self.active_tool) {
            return;
        }
        let Some(primary) = self.selection.primary.clone() else {
            return;
        };
        if self.selection.occurrences.len() == 1
            && self.selection.occurrences.contains(&primary.instance_path)
            && let Some(object) = self.object_of(&primary.instance_path)
            && !object.is_part(&primary.instance_path)
        {
            self.select_clicked_object(object, primary, None, false);
        }
    }

    /// Opens `object` of the open context: one level down.
    pub(crate) fn enter_object(&mut self, object: &PickedObject) -> bool {
        let Some(context) = context_of(&self.document.current(), object) else {
            return false;
        };
        if self.selection.edit_context.last() == Some(&context) {
            return false;
        }
        let mut contexts = self.selection.edit_context.clone();
        contexts.push(context);
        self.open_contexts(contexts);
        true
    }

    /// Opens the one object selected, or the part with the picked face of several.
    pub(crate) fn edit_selected_object(&mut self) -> bool {
        if let Some(id) = self.selection.single_group() {
            return self.enter_group_context(id);
        }
        let objects: BTreeSet<_> = (self.selection.occurrences.iter())
            .filter_map(|path| self.object_of(path))
            .collect();
        let mut paths = self.selection.occurrences.iter();
        let part = match (&self.selection.primary, paths.next(), paths.next()) {
            (Some(primary), _, _) => primary.instance_path.clone(),
            (None, Some(path), None) => path.clone(),
            _ if objects.len() == 1 => {
                return objects.iter().any(|object| self.enter_object(object));
            }
            _ => return false,
        };
        self.enter_occurrence_context(part)
    }

    /// Opens the group `id` through the groups around it.
    pub(crate) fn enter_group_context(&mut self, id: GroupId) -> bool {
        let snapshot = self.document.current();
        if snapshot.group(id).is_none() {
            return false;
        }
        self.open_contexts(contexts_to_group(&snapshot, id));
        true
    }

    /// Opens the object of the open context the clicked part at `path` belongs to: one
    /// level down.
    pub(crate) fn enter_clicked(&mut self, path: &InstancePath) -> bool {
        self.part_is_reached(path)
            && self
                .object_of(path)
                .is_some_and(|object| self.enter_object(&object))
    }

    /// Opens the very part or component at `path`, through the groups and components
    /// around it.
    pub(crate) fn enter_occurrence_context(&mut self, path: InstancePath) -> bool {
        if !self.part_is_reached(&path) {
            return false;
        }
        let object = PickedObject::Occurrence(path.clone());
        if self.is_own_object(&path) {
            return self.enter_object(&object);
        }
        let snapshot = self.document.current();
        let contexts = contexts_to_part(&snapshot, &path).and_then(|mut contexts| {
            contexts.push(context_of(&snapshot, &object)?);
            Some(contexts)
        });
        let Some(contexts) = contexts else {
            return false;
        };
        self.open_contexts(contexts);
        true
    }

    pub(crate) fn open_contexts(&mut self, contexts: Vec<EditContext>) {
        self.cancel_transform_session();
        self.end_transform_correction();
        let component = matches!(contexts.last(), Some(EditContext::Definition { .. }));
        self.selection.edit_context = contexts;
        self.invalidate_pending_import_reviews();
        self.selection.clear();
        self.digest = self.catalog.text(if component {
            "digest-entered-component-context"
        } else {
            "digest-entered-group-context"
        });
    }

    /// Whether the active tool takes whole objects, not the part or face under the pointer.
    pub(crate) const fn tool_takes_objects(&self) -> bool {
        matches!(
            self.active_tool,
            ActiveTool::Select | ActiveTool::Move | ActiveTool::Rotate | ActiveTool::Scale
        )
    }

    /// The group or component a click takes instead of the part under the pointer.
    pub(crate) fn hovered_object(&self) -> Option<PickedObject> {
        let target = self.hover.target.as_ref()?;
        if !self.tool_takes_objects() || matches!(target.element, ElementId::Underlay { .. }) {
            return None;
        }
        self.object_of(&target.instance_path)
            .filter(|object| !object.is_part(&target.instance_path))
    }

    /// Which of the faces under the pointer Tab stops at: the first of each group or
    /// component, and every face of a part that is an object itself.
    pub(crate) fn overlap_choices(&self, pick: &PickResult) -> Vec<usize> {
        let mut seen = BTreeSet::new();
        let hits = pick.overlapping.iter().enumerate();
        hits.filter(|(_, hit)| {
            !self.tool_takes_objects()
                || self
                    .object_of(&hit.reference.instance_path)
                    .filter(|object| !object.is_part(&hit.reference.instance_path))
                    .is_none_or(|object| seen.insert(object))
        })
        .map(|(index, _)| index)
        .collect()
    }

    /// Which of `choices` the hovered face stands for.
    pub(crate) fn overlap_rank(&self, choices: &[usize]) -> usize {
        let object = |index: usize| {
            let hit = self.hover.pick.as_ref()?.overlapping.get(index)?;
            self.object_of(&hit.reference.instance_path)
        };
        let chosen = self.hover.overlap_index;
        let exact = choices.iter().position(|index| *index == chosen);
        exact
            .or_else(|| {
                let chosen = object(chosen)?;
                (choices.iter()).position(|index| object(*index).as_ref() == Some(&chosen))
            })
            .unwrap_or(0)
    }

    /// The world box of `object`, kept while the pointer stays on it: a group of a big
    /// model has hundreds of parts.
    pub(crate) fn hovered_object_bounds(&self, object: &PickedObject) -> Option<[Vec3; 2]> {
        let snapshot = self.document.current();
        self.refresh_interaction_projection_cache(&snapshot);
        let cache = self.hover.projection_cache.borrow();
        let kept = &cache.as_ref()?.object_box;
        if let Some((of, bounds)) = kept.borrow().as_ref()
            && of == object
        {
            return *bounds;
        }
        let objects = match object {
            PickedObject::Group(id) => ObjectSet {
                groups: BTreeSet::from([*id]),
                occurrences: BTreeSet::new(),
            },
            PickedObject::Occurrence(path) | PickedObject::LocalGroup(path) => {
                ObjectSet::loose(BTreeSet::from([path.clone()]))
            }
        };
        let bounds =
            self.rotation_bounds_for(&|path: &InstancePath| objects.holds(&snapshot, path));
        kept.replace(Some((object.clone(), bounds)));
        bounds
    }
}

/// The group of a definition the path of a group inside a component names.
fn context_group(snapshot: &Snapshot, path: &InstancePath) -> Option<LocalGroupKey> {
    let InstancePathStep::Group(local_id) = path.steps().last()? else {
        return None;
    };
    Some(LocalGroupKey {
        definition_id: resolved(snapshot, path)?.definition_id,
        local_id: *local_id,
    })
}
