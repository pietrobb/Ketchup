//! What is selected: groups and loose parts, exact faces and edges, or an underlay.

use crate::app::selection_history::SelectionHistory;
use crate::*;
use ketchup_model::underlay::UnderlayId;

/// `occurrences` holds the loose objects and the parts of the selected groups, those of
/// their subgroups included, so a reader of it sees everything that is selected. A part
/// inside a component is selected through a path it lies in ([`Self::contains`]).
#[derive(Clone, Default)]
pub(crate) struct SelectionState {
    pub(crate) occurrences: BTreeSet<InstancePath>,
    pub(crate) primary: Option<SelectionId>,
    pub(crate) exact_references: BTreeMap<InstancePath, SelectionId>,
    pub(crate) topological: Vec<(SelectionId, SnapshotBoundTopologicalSelection)>,
    /// The groups selected as wholes; none of them lies in another.
    pub(crate) groups: BTreeSet<GroupId>,
    /// The part of `occurrences` that is there because its group is selected.
    group_parts: BTreeSet<InstancePath>,
    /// The part and face the click that selected its group or component landed on.
    pub(crate) clicked: Option<(SelectionId, Option<SnapshotBoundTopologicalSelection>)>,
    /// The exact face the last click of the Select tool landed on and where on it, in the
    /// frame of its part: bodies that end flush share one face, and only the place tells them
    /// apart.
    pub(crate) pointed: Option<(SnapshotBoundTopologicalSelection, [f64; 3])>,
    /// The rim of the opening the last click of the Select tool went through to what it picked.
    pub(crate) through: Option<SnapshotBoundTopologicalSelection>,
    pub(crate) edit_context: Vec<EditContext>,
    /// What was selected as an object of the open context before the last change of the
    /// document, with the revision the change made ([`KetchupApp::selected_whole`]).
    pub(crate) whole: Option<(u64, BTreeSet<PickedObject>)>,
    pub(crate) history: SelectionHistory,
    /// An underlay, selected alone, and the objects picked in its drawing.
    pub(crate) underlay: Option<UnderlaySelection>,
}

/// An underlay selected alone, so Move and Rotate place it, and the objects of its
/// drawing picked in it, by id, so Delete takes them out.
#[derive(Clone, Debug)]
pub(crate) struct UnderlaySelection {
    pub(crate) id: UnderlayId,
    objects: BTreeSet<u32>,
    /// The group of its drawing open to be edited (Peťo 2026-12-08, bod 15): a click picks
    /// one member of it, and the rest of the drawing is drawn faded.
    open_group: Option<BTreeSet<u32>>,
    /// The source of the brush (bod 16): objects clicked or caught by a window take its
    /// properties instead of being picked.
    brush: Option<u32>,
}

/// No objects picked.
static NO_OBJECTS: BTreeSet<u32> = BTreeSet::new();

impl SelectionState {
    pub(crate) fn clear(&mut self) {
        self.occurrences.clear();
        self.primary = None;
        self.exact_references.clear();
        self.topological.clear();
        self.clear_groups();
        self.underlay = None;
    }

    fn clear_groups(&mut self) {
        self.groups.clear();
        self.group_parts.clear();
        self.clicked = None;
        self.pointed = None;
        self.through = None;
    }

    /// Drops the face or edge selected, not the part it is of.
    pub(crate) fn clear_faces(&mut self) {
        self.primary = None;
        self.exact_references.clear();
        self.topological.clear();
        self.clicked = None;
        self.pointed = None;
        self.through = None;
    }

    /// Whether the face `target` names is drawn as selected.
    pub(crate) fn paints(&self, target: &SelectionId) -> bool {
        (self.primary.iter())
            .chain(self.topological.iter().map(|(picked, _)| picked))
            .any(|picked| picked == target)
    }

    /// The one group selected, when nothing else is.
    pub(crate) fn single_group(&self) -> Option<GroupId> {
        let alone = self.groups.len() == 1 && self.occurrences == self.group_parts;
        alone.then(|| self.groups.first().copied()).flatten()
    }

    /// The selected parts that are there because their group is selected.
    pub(crate) fn group_parts(&self) -> &BTreeSet<InstancePath> {
        &self.group_parts
    }

    /// The selected paths no selected group holds.
    pub(crate) fn loose(&self) -> BTreeSet<InstancePath> {
        self.occurrences
            .difference(&self.group_parts)
            .cloned()
            .collect()
    }

    /// Selects `groups`, whose parts are `parts`, beside the loose paths already selected.
    /// Parts selected on their own that one of the groups holds become its parts.
    pub(crate) fn set_groups(&mut self, groups: BTreeSet<GroupId>, parts: BTreeSet<InstancePath>) {
        self.clear_faces();
        self.underlay = None;
        self.occurrences = &self.loose() | &parts;
        self.groups = groups;
        self.group_parts = parts;
    }

    /// Takes the selected groups and their parts from a changed document: `groups` are
    /// those selected in it, with `parts` in them. The parts of a group it no longer has
    /// stay selected on their own.
    pub(crate) fn refresh_groups(
        &mut self,
        groups: BTreeSet<GroupId>,
        parts: BTreeSet<InstancePath>,
    ) {
        if groups == self.groups {
            self.occurrences = self.loose();
        }
        if (self.primary.as_ref()).is_some_and(|part| parts.contains(&part.instance_path)) {
            self.clear_faces();
        }
        self.occurrences.extend(parts.iter().cloned());
        self.groups = groups;
        self.group_parts = parts;
    }

    /// Whether no part, group or drawing is selected.
    pub(crate) fn is_empty(&self) -> bool {
        self.occurrences.is_empty()
            && self.primary.is_none()
            && self.groups.is_empty()
            && self.underlay.is_none()
    }

    /// Selects the underlay `id` alone; a group of it open stays open.
    pub(crate) fn select_underlay(&mut self, id: UnderlayId) {
        let open_group = (self.underlay.take())
            .filter(|selected| selected.id == id)
            .and_then(|selected| selected.open_group);
        self.clear();
        self.underlay = Some(UnderlaySelection {
            id,
            objects: BTreeSet::new(),
            open_group,
            brush: None,
        });
    }

    /// The source of the brush in the selected underlay, while it is on.
    pub(crate) fn underlay_brush(&self) -> Option<u32> {
        self.underlay.as_ref()?.brush
    }

    /// Takes object `source` of the selected underlay as the brush's source, or ends the
    /// brush with `None`.
    pub(crate) fn set_underlay_brush(&mut self, source: Option<u32>) {
        if let Some(selected) = self.underlay.as_mut() {
            selected.brush = source;
        }
    }

    /// The group of the selected underlay's drawing open to be edited.
    pub(crate) fn open_underlay_group(&self) -> Option<&BTreeSet<u32>> {
        self.underlay.as_ref()?.open_group.as_ref()
    }

    /// Opens `group` of the selected underlay's drawing to be edited, or closes the one
    /// open with `None`.
    pub(crate) fn set_open_underlay_group(&mut self, group: Option<BTreeSet<u32>>) {
        if let Some(selected) = self.underlay.as_mut() {
            selected.open_group = group;
        }
    }

    /// The underlay selected, if one is.
    pub(crate) fn underlay(&self) -> Option<UnderlayId> {
        self.underlay.as_ref().map(|selected| selected.id)
    }

    /// The objects of the selected underlay's drawing picked in it.
    pub(crate) fn underlay_objects(&self) -> &BTreeSet<u32> {
        self.underlay
            .as_ref()
            .map_or(&NO_OBJECTS, |selected| &selected.objects)
    }

    /// Picks `object` of the selected underlay's drawing; `additive` adds it to those
    /// picked, or takes it away when it was picked already.
    pub(crate) fn pick_underlay_object(&mut self, object: u32, additive: bool) {
        let Some(selected) = self.underlay.as_mut() else {
            return;
        };
        if !additive {
            selected.objects.clear();
        } else if selected.objects.remove(&object) {
            return;
        }
        selected.objects.insert(object);
    }

    /// Picks `objects` in the selected underlay; `toggle` takes away each of them that
    /// was picked already and adds the rest, as Shift with a click does one by one.
    pub(crate) fn pick_underlay_objects(&mut self, objects: &[u32], toggle: bool) {
        let Some(selected) = self.underlay.as_mut() else {
            return;
        };
        for object in objects {
            if !(toggle && selected.objects.remove(object)) {
                selected.objects.insert(*object);
            }
        }
    }

    /// Keeps picked only the objects `keep` holds.
    pub(crate) fn retain_underlay_objects(&mut self, keep: impl Fn(u32) -> bool) {
        if let Some(selected) = self.underlay.as_mut() {
            selected.objects.retain(|object| keep(*object));
        }
    }

    /// Whether the part at `instance_path` is selected, itself or with the component it is in.
    pub(crate) fn contains(&self, instance_path: &InstancePath) -> bool {
        self.occurrences.contains(instance_path)
            || (!instance_path.is_root()
                && self
                    .occurrences
                    .range(InstancePath::root(instance_path.root_occurrence())..)
                    .take_while(|path| *path < instance_path)
                    .any(|path| path.is_prefix_of(instance_path)))
    }

    pub(crate) fn select_exact(&mut self, selection: SelectionId, additive: bool) {
        self.topological.clear();
        self.underlay = None;
        self.clicked = None;
        self.pointed = None;
        self.through = None;
        let instance_path = selection.instance_path.clone();
        if additive && self.occurrences.contains(&instance_path) {
            self.occurrences.remove(&instance_path);
            // Without one of its parts a group is no longer selected as a whole; the
            // others stay selected on their own.
            if self.group_parts.contains(&instance_path) {
                self.clear_groups();
            }
            self.exact_references.remove(&instance_path);
            if self
                .primary
                .as_ref()
                .is_some_and(|primary| primary.instance_path == selection.instance_path)
            {
                self.primary = self
                    .occurrences
                    .iter()
                    .find_map(|path| self.exact_references.get(path).cloned());
            }
            return;
        }
        if !additive {
            self.occurrences.clear();
            self.exact_references.clear();
            self.clear_groups();
        }
        self.occurrences.insert(instance_path.clone());
        self.exact_references
            .insert(instance_path, selection.clone());
        // Beside a group no one part stands for the selection.
        if !additive || (self.primary.is_none() && self.groups.is_empty()) {
            self.primary = Some(selection);
        }
    }

    pub(crate) fn select_topological(
        &mut self,
        selection: SelectionId,
        topological: SnapshotBoundTopologicalSelection,
        additive: bool,
    ) -> bool {
        let target = topological.target();
        if additive {
            if self.topological.is_empty() {
                self.select_exact(selection.clone(), false);
                self.topological.push((selection, topological));
                return true;
            }
            if self.primary.as_ref().is_none_or(|primary| {
                primary.definition_id != selection.definition_id
                    || primary.instance_path != selection.instance_path
            }) || self.topological.first().is_some_and(|(_, existing)| {
                existing.target().reference.kind != target.reference.kind
                    || existing.target().reference.producer_feature_id
                        != target.reference.producer_feature_id
            }) {
                return false;
            }
            if let Some(index) = self
                .topological
                .iter()
                .position(|(_, existing)| existing.target() == target)
            {
                self.topological.remove(index);
                if self.topological.is_empty() {
                    // Its part goes with it, not what was added beside them.
                    self.occurrences.remove(&selection.instance_path);
                    self.exact_references.remove(&selection.instance_path);
                    self.primary = self.exact_references.values().next().cloned();
                } else {
                    self.primary = Some(self.topological[0].0.clone());
                }
                return true;
            }
            if self.topological.len() == ketchup_model::tolerance::limits::FEATURE_REFERENCES {
                return false;
            }
            self.topological.push((selection, topological));
            self.topological.sort_by(|(_, left), (_, right)| {
                left.target().reference.cmp(&right.target().reference)
            });
            self.primary = Some(self.topological[0].0.clone());
            return true;
        }

        self.select_exact(selection.clone(), false);
        self.topological.push((selection, topological));
        true
    }

    pub(crate) fn select_path(&mut self, instance_path: InstancePath, additive: bool) {
        if additive && self.occurrences.contains(&instance_path) {
            self.occurrences.remove(&instance_path);
        } else {
            if !additive {
                self.occurrences.clear();
                self.clear_groups();
            }
            self.occurrences.insert(instance_path);
        }
        self.clear_faces();
        self.underlay = None;
    }

    pub(crate) fn select_occurrence(&mut self, occurrence_id: OccurrenceId, additive: bool) {
        self.select_path(InstancePath::root(occurrence_id), additive);
    }
}
