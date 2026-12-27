//! What is picked in the viewport that is no part: an annotation or a construction guide.
//! Both are drawn over the model, so a click takes them before what lies under them, and a
//! click on the picked one goes through to the next one there and then to the part. The part
//! selection is empty while one is picked.
use crate::gesture::PressedSelection;
use crate::*;
use ketchup_model::guide::Guide;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PickedMark {
    /// By name.
    Annotation(String),
    /// By where it is, which tells one from every other.
    Guide(Guide),
}

impl KetchupApp {
    /// The picked annotation or guide while nothing else is selected and it is still shown.
    pub(crate) fn current_mark(&self) -> Option<&PickedMark> {
        let mark = self.picked_mark.as_ref()?;
        if !self.selection.is_empty() {
            return None;
        }
        let snapshot = self.document.current();
        let shown = match mark {
            PickedMark::Annotation(name) => (snapshot.annotations().iter())
                .any(|it| it.name == *name && snapshot.tags_visible(&it.tags)),
            PickedMark::Guide(guide) => {
                self.view.contains(ViewFlag::Guides) && snapshot.guides().contains(guide)
            }
        };
        shown.then_some(mark)
    }

    /// The picked annotation's name.
    pub(crate) fn picked_annotation_name(&self) -> Option<&str> {
        match self.current_mark()? {
            PickedMark::Annotation(name) => Some(name),
            PickedMark::Guide(_) => None,
        }
    }

    /// The picked guide.
    #[must_use]
    pub fn picked_guide(&self) -> Option<Guide> {
        match self.current_mark()? {
            PickedMark::Annotation(_) => None,
            PickedMark::Guide(guide) => Some(*guide),
        }
    }

    /// Lets go of what something else was selected over, or what is no longer shown, so it
    /// does not come back once that is deselected or deleted, for the next Delete to remove
    /// unseen (R1223og-SN-3).
    pub(crate) fn drop_covered_mark(&mut self) {
        if self.current_mark().is_none() {
            self.picked_mark = None;
        }
    }

    /// Picks `mark` and says what it is.
    fn pick_mark(&mut self, mark: PickedMark) -> bool {
        let says = match &mark {
            PickedMark::Annotation(name) => {
                let annotations = self.shown_annotations();
                let Some(annotation) = annotations.get(name) else {
                    return false;
                };
                self.picked_annotation_text(&annotations, annotation)
            }
            PickedMark::Guide(guide) => self.catalog.text(match guide {
                Guide::Line { .. } => "digest-guide-picked",
                Guide::Point { .. } => "digest-guide-point-picked",
            }),
        };
        self.clear_selection();
        self.picked_space = None;
        self.picked_dimension = None;
        self.picked_joint = None;
        self.picked_mark = Some(mark);
        self.digest = says;
        true
    }

    /// What is under `pointer`: the shown annotations, the last drawn first as it is on top,
    /// then the shown guides, the nearest first.
    fn marks_under(&self, context: &egui::Context, pointer: Pos2, rect: Rect) -> Vec<PickedMark> {
        let annotations = self.annotations_under(context, pointer, rect);
        let guides = self.guides_under(pointer, rect);
        (annotations.into_iter().map(PickedMark::Annotation))
            .chain(guides.into_iter().map(PickedMark::Guide))
            .collect()
    }

    /// Picks what is under `pointer`; a click beside every annotation and guide lets go of
    /// the picked one. A click on the picked one goes through to what lies under it, so a
    /// wall under labels that keep their size on screen as the plan is zoomed out is still
    /// picked (review 2026-10-24 UI-26). Whether one was picked.
    ///
    /// A guide runs across the whole view, so it is not in the way of the grips of a picked
    /// drawing object, of a click with Shift, which adds to the selection, or of a selection
    /// window begun on it.
    pub(crate) fn pick_mark_at(&mut self, ui: &egui::Ui, pointer: Pos2, rect: Rect) -> bool {
        let before = self.selection.clone();
        let mut under = self.marks_under(ui.ctx(), pointer, rect);
        if ui.input(|input| input.modifiers.shift)
            || self.underlay_grip_at_screen(pointer, rect).is_some()
        {
            under.retain(|mark| matches!(mark, PickedMark::Annotation(_)));
        }
        let picked =
            (self.current_mark()).and_then(|picked| under.iter().position(|mark| mark == picked));
        let Some(mark) = under.get(picked.map_or(0, |at| at + 1)).cloned() else {
            self.picked_mark = None;
            return false;
        };
        let guide = matches!(mark, PickedMark::Guide(_));
        if !self.pick_mark(mark) {
            return false;
        }
        let part = (self.hover.target.as_ref()).filter(|_| guide);
        let pressed = part.map(|hit| hit.instance_path.clone());
        self.hover.presses = [self.hover.presses[1].take(), pressed];
        self.hover.press_points = [self.hover.press_points[1].take(), None];
        if guide {
            self.gesture.drag.open(SelectionWindowDrag {
                start: pointer,
                cursor: pointer,
                additive: false,
                pressed: Some(PressedSelection {
                    revision: self.document_revision(),
                    other: before,
                    window_drawn: false,
                }),
            });
        }
        true
    }

    /// A right-click with Select picks what is on top there, or keeps the picked one when it
    /// is under it too, so the menu acts on what was pointed at; one on a selected part keeps
    /// the selection. Whether an annotation or a guide is picked by it.
    pub(crate) fn right_click_mark(&mut self, response: &egui::Response) -> bool {
        let on_selected = (self.hover.target.as_ref())
            .is_some_and(|target| self.selection.contains(&target.instance_path));
        let Some(pointer) = response.interact_pointer_pos() else {
            return false;
        };
        if on_selected || self.active_tool != ActiveTool::Select {
            return false;
        }
        let under = self.marks_under(&response.ctx, pointer, response.rect);
        if (self.current_mark()).is_some_and(|picked| under.contains(picked)) {
            return true;
        }
        (under.into_iter().next()).is_some_and(|mark| self.pick_mark(mark))
    }

    /// The rows the viewport's right-click menu shows for what is picked.
    pub(crate) fn mark_menu_rows(&mut self, ui: &mut egui::Ui) {
        let Some(mark) = self.current_mark().cloned() else {
            return;
        };
        if let PickedMark::Annotation(name) = &mark {
            ui.label(
                egui::RichText::new(name)
                    .color(self.palette().faint)
                    .size(SHELL_SMALL_SIZE),
            );
            ui.separator();
        }
        self.menu_command(ui, AppCommand::Delete);
        if matches!(mark, PickedMark::Guide(_)) {
            self.menu_command(ui, AppCommand::DeleteGuides);
            self.menu_command(ui, AppCommand::View(ViewFlag::Guides));
            ui.separator();
        }
    }

    /// Deletes `mark` as one Undo step.
    pub(crate) fn delete_mark(&mut self, mark: &PickedMark) -> bool {
        match mark {
            PickedMark::Annotation(name) => self.delete_picked_annotation(name),
            PickedMark::Guide(deleted) => {
                let done = self.delete_guides(|guide| guide == deleted).is_some();
                if done {
                    self.digest = self.catalog.text(match deleted {
                        Guide::Line { .. } => "digest-guide-deleted",
                        Guide::Point { .. } => "digest-guide-point-deleted",
                    });
                }
                done
            }
        }
    }

    /// Edit > Delete guides, hidden ones as well.
    pub(crate) fn delete_every_guide(&mut self) {
        if let Some(count) = self.delete_guides(|_| true) {
            self.digest = self.catalog.format(
                "digest-guides-deleted",
                &BTreeMap::from([("count", count.to_string())]),
            );
        }
    }

    /// Deletes the guides `which` names; how many there were.
    fn delete_guides(&mut self, which: impl Fn(&Guide) -> bool) -> Option<usize> {
        let mut guides = self.document.current().guides().to_vec();
        let before = guides.len();
        guides.retain(|guide| !which(guide));
        let deleted = before - guides.len();
        self.commit_batch(&CommandBatch::new(vec![CanonicalCommand::SetGuides {
            guides,
        }]))
        .then_some(deleted)
    }
}
