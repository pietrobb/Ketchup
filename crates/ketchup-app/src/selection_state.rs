//! What is selected: parts, a group, exact faces and edges, or an underlay.

use crate::*;
use ketchup_model::underlay::UnderlayId;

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
        self.selected_group = None;
        self.underlay = None;
    }

    /// Whether no part, group or drawing is selected.
    pub(crate) fn is_empty(&self) -> bool {
        self.occurrences.is_empty()
            && self.primary.is_none()
            && self.selected_group.is_none()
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

    pub(crate) fn contains(&self, instance_path: &InstancePath) -> bool {
        self.occurrences.contains(instance_path)
    }

    pub(crate) fn select_exact(&mut self, selection: SelectionId, additive: bool) {
        self.topological.clear();
        self.underlay = None;
        let instance_path = selection.instance_path.clone();
        if additive && self.occurrences.contains(&instance_path) {
            self.occurrences.remove(&instance_path);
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
            self.selected_group = None;
            return;
        }
        if !additive {
            self.occurrences.clear();
            self.exact_references.clear();
        }
        self.occurrences.insert(instance_path.clone());
        self.exact_references
            .insert(instance_path, selection.clone());
        if !additive || self.primary.is_none() {
            self.primary = Some(selection);
        }
        self.selected_group = None;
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
                    self.occurrences.clear();
                    self.primary = None;
                    self.exact_references.clear();
                    self.selected_group = None;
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
            }
            self.occurrences.insert(instance_path);
        }
        self.primary = None;
        self.exact_references.clear();
        self.topological.clear();
        self.selected_group = None;
        self.underlay = None;
    }

    pub(crate) fn select_occurrence(&mut self, occurrence_id: OccurrenceId, additive: bool) {
        self.select_path(InstancePath::root(occurrence_id), additive);
    }
}
