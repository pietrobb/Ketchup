//! Groups of a drawing's objects (Peťo 2026-12-08, bod 15): Ctrl+G makes the objects
//! picked in a drawing one group, Ctrl+Shift+G ends it; a click on one member picks the
//! whole group. A double-click on a member opens the group to be edited: a click then picks
//! one member, and the rest of the drawing is drawn faded until Esc or a double-click
//! outside the group closes it.

use super::underlay_edit::{FindRegions, UnderlayEditError};
use super::underlay_loose_dimensions::DrawingEdited;
use crate::*;
use ketchup_model::underlay::groups::{plan_underlay_grouping, plan_underlay_ungrouping};
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::{Underlay, UnderlayId};

/// The most points the members of an open group are drawn with in one frame.
const MAX_OPEN_GROUP_POINTS: usize = 100_000;

impl KetchupApp {
    /// The group `object` of `underlay` is in: one made in Kečup, else one its drawing
    /// names (an AutoCAD GROUP read with it), members taken out left out.
    pub(crate) fn underlay_group_of(
        &self,
        underlay: &Underlay,
        object: u32,
    ) -> Option<BTreeSet<u32>> {
        let read = self.cached_decoded_underlay_lines(underlay);
        let groups = read
            .as_ref()
            .map_or(&[][..], |lines| lines.objects().groups.as_slice());
        underlay.edits.group_of(groups, object)
    }

    /// `objects` of `underlay` with the other members of each one's group, but for the
    /// group open to be edited, whose members are picked alone.
    pub(crate) fn with_underlay_groups(&self, underlay: UnderlayId, objects: &[u32]) -> Vec<u32> {
        let mut all: BTreeSet<u32> = objects.iter().copied().collect();
        let snapshot = self.document.current();
        let Some(found) = snapshot.underlay(underlay) else {
            return all.into_iter().collect();
        };
        let open = self
            .selection
            .open_underlay_group()
            .filter(|_| self.selected_underlay() == Some(underlay));
        for object in objects {
            if !open.is_some_and(|group| group.contains(object))
                && let Some(group) = self.underlay_group_of(found, *object)
            {
                all.extend(group);
            }
        }
        all.into_iter().collect()
    }

    /// Picks `object` of the selected underlay with the rest of its group, as a click does;
    /// `keep` adds them to those picked, or takes them away when it was picked.
    pub(crate) fn pick_underlay_object_with_group(
        &mut self,
        underlay: UnderlayId,
        object: u32,
        keep: bool,
    ) {
        let members = self.with_underlay_groups(underlay, &[object]);
        if keep && self.selection.underlay_objects().contains(&object) {
            self.selection
                .retain_underlay_objects(|picked| !members.contains(&picked));
        } else {
            self.selection.pick_underlay_objects(&members, false);
        }
    }

    /// The objects picked in a drawing when Group would make a new group of them: two or
    /// more, not all of one group already.
    pub(crate) fn underlay_grouping_source(&self) -> Option<(UnderlayId, Vec<u32>)> {
        let (underlay, picked) = self.picked_underlay_objects()?;
        let snapshot = self.document.current();
        let found = snapshot.underlay(underlay)?;
        let one_group = self
            .underlay_group_of(found, picked[0])
            .is_some_and(|group| {
                group.len() == picked.len() && picked.iter().all(|object| group.contains(object))
            });
        (picked.len() >= 2 && !one_group).then_some((underlay, picked))
    }

    /// Whether an object picked in a drawing is in a group Ungroup would end.
    pub(crate) fn picked_underlay_objects_grouped(&self) -> bool {
        self.picked_underlay_objects()
            .is_some_and(|(underlay, picked)| {
                let snapshot = self.document.current();
                snapshot.underlay(underlay).is_some_and(|found| {
                    picked
                        .iter()
                        .any(|object| self.underlay_group_of(found, *object).is_some())
                })
            })
    }

    /// Group (Ctrl+G): of the objects picked in a drawing, else of the selected parts.
    pub(crate) fn group_command(&mut self) {
        if self.underlay_grouping_source().is_some() {
            self.group_picked_underlay_objects();
        } else {
            self.group_selected();
        }
    }

    /// Ungroup (Ctrl+Shift+G): of a group of the drawing an object picked is in, else of the
    /// selected groups and components.
    pub(crate) fn ungroup_command(&mut self) {
        if self.picked_underlay_objects_grouped() {
            self.ungroup_picked_underlay_objects();
        } else {
            self.ungroup_selected();
        }
    }

    /// Group (Ctrl+G) on objects picked in a drawing: they and the groups they are in
    /// become one group, one Undo step; they stay picked.
    pub(crate) fn group_picked_underlay_objects(&mut self) -> bool {
        let Some((underlay, ids)) = self.underlay_grouping_source() else {
            return false;
        };
        let grouped = self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, |s, lines| {
            plan_underlay_grouping(s, underlay, lines, &ids)
        });
        self.after_group_edit(underlay, grouped, |app| {
            app.group_picked_underlay_objects();
        })
    }

    /// Ungroup (Ctrl+Shift+G) on objects picked in a drawing: every group one of them is in
    /// ends, one Undo step.
    pub(crate) fn ungroup_picked_underlay_objects(&mut self) -> bool {
        let Some((underlay, ids)) = self.picked_underlay_objects() else {
            return false;
        };
        let ended = self.edit_underlay_drawing(underlay, FindRegions::OffUiThread, |s, lines| {
            plan_underlay_ungrouping(s, underlay, lines, &ids)
        });
        self.after_group_edit(underlay, ended, |app| {
            app.ungroup_picked_underlay_objects();
        })
    }

    /// Says what a group edit of `underlay` did, keeping its objects picked, or waits for
    /// the areas that follow the drawing and does it again with `redo`.
    fn after_group_edit(
        &mut self,
        underlay: UnderlayId,
        result: Result<DrawingEdited, UnderlayEditError>,
        redo: impl FnOnce(&mut Self) + 'static,
    ) -> bool {
        match result {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, redo);
                true
            }
            Ok(_) => {
                self.selection.set_open_underlay_group(None);
                let picked = self.selection.underlay_objects().clone();
                let snapshot = self.document.current();
                let group = snapshot.underlay(underlay).and_then(|found| {
                    picked
                        .first()
                        .and_then(|first| self.underlay_group_of(found, *first))
                });
                self.digest = match group {
                    Some(group) => self.catalog.format(
                        "digest-underlay-grouped",
                        &BTreeMap::from([("count", group.len().to_string())]),
                    ),
                    None => self.catalog.text("digest-underlay-ungrouped"),
                };
                true
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "digest-underlay-edit-failed",
                    &BTreeMap::from([("reason", error.to_string())]),
                );
                false
            }
        }
    }

    /// A still double-click of Select off any part on a drawing: on a member of a group it
    /// opens the group to be edited, on a text it picks it with the cursor in its letters on
    /// the Text card, else it selects the whole drawing, which Move and Rotate
    /// then place (a click picks one object of it).
    pub(crate) fn double_click_on_drawing(&mut self, response: &egui::Response) {
        let still_double_click = self.active_tool == ActiveTool::Select
            && response.double_clicked()
            && self.hover.target.is_none()
            && matches!(self.hover.press_points, [Some(first), Some(second)]
                if first.distance(second) <= 4.0);
        if !still_double_click {
            return;
        }
        if let Some((underlay, object)) = self.double_clicked_underlay_object(response)
            && (self.double_click_underlay_group(underlay, object)
                || self.double_click_underlay_text(underlay, object))
        {
            return;
        }
        if let Some(id) = (self.hover.snap.as_ref())
            .and_then(|snap| super::underlay_snapping::underlay_of(&snap.reference))
        {
            self.select_whole_underlay(id);
        }
    }

    /// A double-click of Select on `object` of `underlay`: opens its group to be edited and
    /// picks the object alone; a double-click outside the group open closes it. False when
    /// the object is in no group and none is open, so the double-click does what it did.
    pub(crate) fn double_click_underlay_group(
        &mut self,
        underlay: UnderlayId,
        object: u32,
    ) -> bool {
        let open = (self.selected_underlay() == Some(underlay))
            .then(|| self.selection.open_underlay_group().cloned())
            .flatten();
        if let Some(open) = open {
            if open.contains(&object) {
                return true;
            }
            self.selection.set_open_underlay_group(None);
            self.pick_underlay_object_id(underlay, object, false);
            self.digest = self.catalog.text("digest-underlay-group-closed");
            return true;
        }
        let snapshot = self.document.current();
        let Some(group) = snapshot
            .underlay(underlay)
            .and_then(|found| self.underlay_group_of(found, object))
        else {
            return false;
        };
        self.select_underlay(underlay);
        let count = group.len();
        self.selection.set_open_underlay_group(Some(group));
        self.selection.pick_underlay_objects(&[object], false);
        self.digest = self.catalog.format(
            "digest-underlay-group-opened",
            &BTreeMap::from([("count", count.to_string())]),
        );
        true
    }

    /// The top-level object of a drawing a double-click of Select was on: the one whose
    /// line it snapped to, or else whose text or fill it was over.
    pub(crate) fn double_clicked_underlay_object(
        &self,
        response: &egui::Response,
    ) -> Option<(UnderlayId, u32)> {
        let snapped = self
            .hover
            .snap
            .as_ref()
            .and_then(|snap| match snap.reference.element {
                ElementId::Underlay { underlay, segment } => Some((underlay, segment)),
                _ => None,
            });
        match snapped {
            Some((underlay, segment)) => self
                .underlay_object_at(underlay, segment)
                .map(|object| (underlay, object)),
            None => self.underlay_object_at_screen(
                response.interact_pointer_pos().or(response.hover_pos())?,
                response.rect,
            ),
        }
    }

    /// While a group of a drawing is open, fades all else in the drawing area and draws
    /// its members over the fade.
    pub(crate) fn paint_open_underlay_group(&self, painter: &egui::Painter, rect: Rect) {
        let (Some(id), Some(group)) = (
            self.selected_underlay(),
            self.selection.open_underlay_group(),
        ) else {
            return;
        };
        let snapshot = self.document.current();
        let Some(underlay) = snapshot.underlay(id) else {
            return;
        };
        let Some(lines) = self.cached_underlay_lines(underlay) else {
            return;
        };
        let palette = self.palette();
        let painter = painter.with_clip_rect(rect);
        painter.rect_filled(rect, 0.0, palette.bg.gamma_multiply(0.7));
        let stroke = Stroke::new(1.5_f32, palette.text);
        let index = ObjectIndex::with_tree(&lines, self.cached_object_tree(underlay, &lines));
        let shown = |layer| Self::underlay_layer_shown(&snapshot, underlay, layer);
        let placement = underlay.world_transform();
        let mut budget = MAX_OPEN_GROUP_POINTS;
        for object in group {
            for run in index.outlines(*object, shown, crate::renderer::underlay::text::cells) {
                if run.len() > budget {
                    return;
                }
                budget -= run.len();
                let points = run
                    .iter()
                    .map(|[x, y]| {
                        let world = transform_model_point(placement, Vec3::new(*x, *y, 0.0));
                        self.project(world, rect)
                    })
                    .collect::<Vec<_>>();
                painter.add(egui::Shape::line(points, stroke));
            }
        }
    }
}
