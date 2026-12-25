//! Select All, Cut and Duplicate (Ctrl+A, Ctrl+X, Ctrl+D) of the objects of a drawing, as
//! they are of parts (R1223og-UL-G8).

use super::underlay_edit::{FindRegions, UnderlayEditError};
use crate::*;
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::objects::Affine;
use ketchup_model::underlay::{Underlay, UnderlayId};

/// How far beside the original a duplicate lies, as one of a part does, in millimetres of
/// the document.
const BESIDE_MM: f64 = 100.0;

impl KetchupApp {
    /// The drawing Select All picks the objects of: the selected one or one with objects
    /// picked, with no part selected the one drawn into, and with no part to select the one
    /// drawn last of those shown.
    pub(crate) fn underlay_to_select_all(&self) -> Option<UnderlayId> {
        let snapshot = self.document.current();
        let shown = |underlay: &Underlay| {
            (0..underlay.layers.len())
                .any(|layer| Self::underlay_layer_shown(&snapshot, underlay, layer))
        };
        let no_part = self.selection.primary.is_none()
            && self.selection.occurrences.is_empty()
            && self.selection.groups.is_empty();
        self.selected_underlay()
            .or_else(|| {
                let into = self.underlay_draw_target().filter(|_| no_part)?;
                Some(into.underlay)
            })
            .and_then(|id| snapshot.underlay(id))
            .filter(|underlay| shown(underlay))
            .or_else(|| {
                let alone = self.context_objects().is_empty();
                let underlays = snapshot.underlays().filter(|_| alone);
                underlays.filter(|underlay| shown(underlay)).last()
            })
            .map(|underlay| underlay.id)
    }

    /// Select All: the lines of the drawing worked in, else the parts.
    pub(crate) fn select_all_worked_on(&mut self) {
        match self.underlay_to_select_all() {
            Some(id) => self.select_all_underlay_objects(id),
            None => {
                self.select_all();
            }
        }
    }

    /// Picks every object of the drawing `id` that draws on a shown layer.
    pub(crate) fn select_all_underlay_objects(&mut self, id: UnderlayId) {
        let snapshot = self.document.current();
        let all = snapshot.underlay(id).and_then(|underlay| {
            let lines = self.cached_underlay_lines(underlay)?;
            let index = ObjectIndex::with_tree(&lines, self.cached_object_tree(underlay, &lines));
            let shown = |layer| Self::underlay_layer_shown(&snapshot, underlay, layer);
            Some(index.on_shown_layers(shown))
        });
        match all {
            Some(all) => self.pick_underlay_objects(id, &all, false),
            None => self.refuse_underlay_edit(UnderlayEditError::NoLines.to_string()),
        }
    }

    /// Cut of the objects picked in a drawing: to the clipboard, and only then out of the
    /// drawing, one Undo step. Whether they are in the clipboard: a deletion refused, which
    /// the status line says, leaves them there.
    pub(crate) fn cut_drawing_objects(&mut self, id: UnderlayId, objects: Vec<u32>) -> bool {
        if !self.copy_drawing_objects(id, objects.clone()) {
            return false;
        }
        self.delete_underlay_objects_in_window(id, objects, "digest-underlay-objects-cut");
        true
    }

    /// Duplicate of the objects `objects` picked in the drawing `id`: copies of them beside
    /// them, picked in their place, one Undo step.
    pub(crate) fn duplicate_drawing_objects(&mut self, id: UnderlayId, objects: Vec<u32>) -> bool {
        let map = Transform::from_translation(BESIDE_MM, BESIDE_MM, 0.0);
        let map: Option<Affine> = map.ok().and_then(|edit| self.map_of_lines(id, edit));
        let lines_of = |app: &Self| {
            let snapshot = app.document.current();
            app.cached_underlay_lines(snapshot.underlay(id)?)
        };
        let (Some(map), Some(before)) = (map, lines_of(self)) else {
            self.refuse_underlay_edit(UnderlayEditError::NoLines.to_string());
            return false;
        };
        let find = FindRegions::OffUiThread;
        let changes = match self.transform_underlay_objects(id, &objects, &map, true, find) {
            Ok(changes) => changes,
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.duplicate_drawing_objects(id, objects);
                });
                return true;
            }
            Err(refused) => {
                self.refuse_underlay_edit(refused.to_string());
                return false;
            }
        };
        let made = lines_of(self).map_or_else(Vec::new, |lines| {
            let index = ObjectIndex::new(&lines);
            let first = before.objects().objects.len();
            let mut made = index.on_shown_layers(|_| true);
            made.retain(|id| usize::try_from(*id).is_ok_and(|id| id >= first));
            made
        });
        self.select_underlay(id);
        self.selection.pick_underlay_objects(&made, false);
        let count = BTreeMap::from([("count", objects.len().to_string())]);
        self.digest = self
            .catalog
            .format("digest-underlay-objects-duplicated", &count)
            + &self.followed_note(&changes);
        true
    }
}
