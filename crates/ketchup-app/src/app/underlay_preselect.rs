//! Preselection of a drawing's objects (Peťo 2026-12-08, body 4 a 13): while Select waits
//! for a click, the object a click would pick is drawn faintly highlighted, whole, in a
//! color apart from the accent of what is picked; while the pointer is over a layer's row
//! in Layers, all objects of that layer are. The highlight goes when the pointer leaves.

use crate::*;
use ketchup_model::underlay::object_query::ObjectIndex;
use ketchup_model::underlay::{Underlay, UnderlayId};
use std::cell::RefCell;

/// The most points the preselected objects are drawn with in one frame.
const MAX_PRESELECTED_POINTS: usize = 100_000;

impl KetchupApp {
    /// Finds the object of a drawing under `pointer` a click of Select would pick: the
    /// one whose line the pointer is on, or else whose text or fill it is over. Nothing
    /// while another tool or a drag is under way, or a part of the model is in front.
    /// Texts are looked through again only when `moved`, the pointer or what it is on.
    pub(crate) fn update_underlay_preselection(
        &mut self,
        pointer: Option<Pos2>,
        rect: Rect,
        moved: bool,
    ) {
        if pointer.is_some() {
            // The pointer is in the drawing area, not over a row of Layers.
            self.hover.layer_row = None;
        }
        // A press not yet drawn on to a window is a click so far.
        let clicking = (self.gesture.drag)
            .get::<SelectionWindowDrag>()
            .is_some_and(|drag| !drag.is_drawn());
        let waits_for_click =
            self.active_tool == ActiveTool::Select && (self.gesture.drag.is_none() || clicking);
        let Some(pointer) = pointer.filter(|_| waits_for_click) else {
            self.hover.underlay_object = None;
            return;
        };
        if !moved {
            return;
        }
        // As a press of Select picks: a line of a drawing it snaps to where no part is
        // under the pointer, else the text or fill there.
        let snapped = self
            .hover
            .snap
            .as_ref()
            .and_then(|snap| match snap.reference.element {
                ElementId::Underlay { underlay, segment } => Some((underlay, segment)),
                _ => None,
            });
        self.hover.underlay_object = match (&self.hover.target, snapped) {
            (Some(_), _) => None,
            (None, Some((underlay, segment))) => self
                .underlay_object_at(underlay, segment)
                .map(|object| (underlay, object)),
            (None, None) => self.underlay_object_at_screen(pointer, rect),
        };
    }

    /// The objects drawn preselected, by drawing: the one under the pointer, or all of
    /// the layer whose row in Layers the pointer is over, each with the layers of its
    /// drawing it shows itself on.
    pub(crate) fn preselected_underlay_objects(&self) -> Vec<(UnderlayId, Vec<u32>)> {
        let snapshot = self.document.current();
        if let Some(tag) = self.hover.layer_row {
            return snapshot
                .underlays()
                .filter_map(|underlay| {
                    let lines = self.cached_underlay_lines(underlay)?;
                    let index =
                        ObjectIndex::with_tree(&lines, self.cached_object_tree(underlay, &lines));
                    let on_row = |layer| Self::on_layer_row(&snapshot, underlay, layer, tag);
                    let ids = (0..index.len())
                        .filter_map(|index| u32::try_from(index).ok())
                        .filter(|id| index.object(*id).is_some_and(|o| o.parent.is_none()))
                        .filter(|id| {
                            !index
                                .outlines(*id, on_row, crate::renderer::underlay::text::cells)
                                .is_empty()
                        })
                        .collect::<Vec<_>>();
                    (!ids.is_empty()).then_some((underlay.id, ids))
                })
                .collect();
        }
        self.hover
            .underlay_object
            .filter(|(underlay, _)| snapshot.underlay(*underlay).is_some())
            .into_iter()
            .map(|(underlay, object)| (underlay, self.with_underlay_groups(underlay, &[object])))
            .collect()
    }

    /// What the pointer is on: the part a click would take and what it snaps to.
    pub(crate) fn hovered_references(&self) -> [Option<SelectionId>; 2] {
        let snap = self.hover.snap.as_ref().map(|snap| snap.reference.clone());
        [self.hover.target.clone(), snap]
    }

    /// Whether `layer` of `underlay` is shown and listed under the row of `tag`: the
    /// layer's own row, or its drawing's row, which holds all its layers.
    fn on_layer_row(snapshot: &Snapshot, underlay: &Underlay, layer: usize, tag: TagId) -> bool {
        Self::underlay_layer_shown(snapshot, underlay, layer)
            && (underlay.tag == tag
                || underlay
                    .layers
                    .get(layer)
                    .is_some_and(|layer| layer.tag == tag))
    }

    /// Draws the preselected objects faintly in a color apart from the accent, under
    /// what is picked.
    pub(crate) fn paint_preselected_underlay_objects(&self, painter: &egui::Painter, rect: Rect) {
        let preselected = self.preselected_underlay_objects();
        if preselected.is_empty() {
            return;
        }
        let tag = self.hover.layer_row;
        let snapshot = self.document.current();
        let color = if self.palette().dark {
            Color32::from_rgba_unmultiplied(110, 180, 255, 120)
        } else {
            Color32::from_rgba_unmultiplied(20, 100, 210, 110)
        };
        let stroke = Stroke::new(4.0_f32, color);
        let shade = color.gamma_multiply(0.35);
        let painter = painter.with_clip_rect(rect);
        let mut budget = MAX_PRESELECTED_POINTS;
        for (id, objects) in preselected {
            let Some(underlay) = snapshot.underlay(id) else {
                continue;
            };
            let Some(lines) = self.cached_underlay_lines(underlay) else {
                continue;
            };
            let index = ObjectIndex::with_tree(&lines, self.cached_object_tree(underlay, &lines));
            let shown = |layer| match tag {
                Some(tag) => Self::on_layer_row(&snapshot, underlay, layer, tag),
                None => Self::underlay_layer_shown(&snapshot, underlay, layer),
            };
            let placement = underlay.world_transform();
            let on_screen = |[x, y]: &[f64; 2]| {
                self.project(
                    transform_model_point(placement, Vec3::new(*x, *y, 0.0)),
                    rect,
                )
            };
            for object in objects {
                // A text is shaded behind, not framed letter by letter (Peťo bod 10).
                let backdrops = RefCell::new(Vec::new());
                let runs = index.outlines(object, shown, |text| {
                    backdrops
                        .borrow_mut()
                        .extend(crate::renderer::underlay::text::backdrop(text));
                    Vec::new()
                });
                for backdrop in backdrops.into_inner() {
                    let points = backdrop.iter().map(on_screen).collect();
                    painter.add(egui::Shape::convex_polygon(points, shade, Stroke::NONE));
                }
                for run in runs {
                    if run.len() > budget {
                        return;
                    }
                    budget -= run.len();
                    let points = run.iter().map(on_screen).collect::<Vec<_>>();
                    painter.add(egui::Shape::line(points, stroke));
                }
            }
        }
    }
}
