//! Undo of a view placed on its sheet in the preview (R1223og-AN-8). The places are kept
//! with the sheet settings, beside the document's steps, so what was changed of them is
//! remembered here with the revision it was changed at: Undo in the window takes back
//! whichever came last, the place or the step.

use crate::*;
use ketchup_manufacturing::project_drawings::{ViewId, ViewPlace};

/// Where a view was kept before and after it was placed, `None` where the set lays it out.
struct PlaceChange {
    /// The revision of the document then.
    revision: u64,
    view: ViewId,
    before: Option<ViewPlace>,
    after: Option<ViewPlace>,
}

/// The places given in the document opened, the last at the end.
#[derive(Default)]
pub(crate) struct ViewPlaceHistory {
    done: Vec<PlaceChange>,
    /// Those taken back, and the revision the document's next step was to get then: once it
    /// was made, they are not placed again, as undone steps are not.
    undone: Vec<PlaceChange>,
    next_revision: u64,
}

impl KetchupApp {
    /// Undo in the window, or Redo when `redo`: of a view's place or of a step of the
    /// document, whichever comes next, said in the status line.
    pub(crate) fn step_in_history(&mut self, redo: bool) {
        if !self.ephemeral_edit_active() && self.take_back_view_place(redo) {
            return;
        }
        let (changed, said) = if redo {
            (self.redo(), "digest-redo")
        } else {
            (self.undo(), "digest-undo")
        };
        if changed {
            self.digest = self.catalog.text(said);
        }
    }

    /// Keeps view `view` at `place` in the document's sheet settings, so that every later
    /// export lays it out there, or takes out its kept place; Undo takes that back. Kept
    /// settings that do not read are left as they are, and the error answered.
    pub(crate) fn place_sheet_view(
        &mut self,
        view: ViewId,
        place: Option<ViewPlace>,
    ) -> Result<(), serde_json::Error> {
        let before = self.kept_view_place(view)?;
        if before == place {
            return Ok(());
        }
        self.keep_view_place(view, place)?;
        let places = &mut self.drawings.view_places;
        places.undone.clear();
        places.done.push(PlaceChange {
            revision: self.document.current().revision_id(),
            view,
            before,
            after: place,
        });
        Ok(())
    }

    /// Whether Undo, or Redo when `redo`, changes a view's place and not the model.
    pub(crate) fn view_place_is_next(&self, redo: bool) -> bool {
        self.next_view_place(redo).is_some()
    }

    /// Takes back the last place given to a view, or gives it again when `redo`. False when
    /// a step of the document comes first.
    fn take_back_view_place(&mut self, redo: bool) -> bool {
        let Some(index) = self.next_view_place(redo) else {
            return false;
        };
        let next_revision = self.document.next_revision_id();
        let places = &mut self.drawings.view_places;
        let (view, place) = if redo {
            let change = places.undone.remove(index);
            let to = (change.view, change.after);
            places.done.push(change);
            to
        } else {
            if places.next_revision != next_revision {
                places.undone.clear();
                places.next_revision = next_revision;
            }
            let change = places.done.remove(index);
            let to = (change.view, change.before);
            places.undone.push(change);
            to
        };
        self.digest = match self.keep_view_place(view, place) {
            Ok(()) if redo => self.catalog.text("digest-view-place-redone"),
            Ok(()) => self.catalog.text("digest-view-place-undone"),
            Err(error) => error.to_string(),
        };
        true
    }

    /// The change of a place that comes next: the last one made at the document's revision
    /// whose view is still where it left it, not placed elsewhere by an export since.
    fn next_view_place(&self, redo: bool) -> Option<usize> {
        let places = &self.drawings.view_places;
        if redo && places.next_revision != self.document.next_revision_id() {
            return None;
        }
        let changes = if redo { &places.undone } else { &places.done };
        let revision = self.document.current().revision_id();
        if changes.iter().all(|change| change.revision != revision) {
            return None;
        }
        let kept = self.stored_sheet_settings().ok()?.view_places;
        changes.iter().rposition(|change| {
            let left = if redo { change.before } else { change.after };
            let now = kept.iter().find(|kept| kept.view == change.view);
            change.revision == revision && now == left.as_ref()
        })
    }

    fn kept_view_place(&self, view: ViewId) -> Result<Option<ViewPlace>, serde_json::Error> {
        let kept = self.stored_sheet_settings()?.view_places;
        Ok(kept.into_iter().find(|kept| kept.view == view))
    }

    fn keep_view_place(
        &mut self,
        view: ViewId,
        place: Option<ViewPlace>,
    ) -> Result<(), serde_json::Error> {
        let mut settings = self.stored_sheet_settings()?;
        settings.view_places.retain(|kept| kept.view != view);
        settings.view_places.extend(place);
        self.store_sheet_settings(settings);
        self.drawings.preview.outdated = true;
        Ok(())
    }
}
