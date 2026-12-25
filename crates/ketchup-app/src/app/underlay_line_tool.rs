//! The Trim, Extend and Offset line tools on an underlay's drawing: a click on a line of
//! the drawing trims away its piece between the lines that cross it there, or extends its
//! nearer end to the next line it meets; Offset takes a click on the line, then one on the
//! side (a typed length sets the distance). Mirror with objects of a drawing picked flips
//! them across a line of two clicks. Each is one Undo step.

use crate::app::underlay_edit::{FindRegions, UnderlayEditError};
use crate::*;
use ketchup_model::underlay::UnderlayId;
use ketchup_model::underlay::line_edit::{LineEdit, is_straight_line};
use ketchup_model::underlay::objects::Affine;

impl KetchupApp {
    /// The drawing, the object of it whose line is nearest `pointer`, and the point of
    /// that line under it in the millimetres of the drawing's lines.
    pub(crate) fn underlay_line_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<(UnderlayId, u32, [f64; 2])> {
        let (underlay, segment, point) = self
            .underlay_snaps_at_screen(pointer, rect, 8.0)
            .into_iter()
            .filter_map(|(reference, _, point)| match reference.element {
                ElementId::Underlay { underlay, segment } => Some((
                    self.project(point, rect).distance(pointer),
                    underlay,
                    segment,
                    point,
                )),
                _ => None,
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, underlay, segment, point)| (underlay, segment, point))?;
        let object = self.underlay_object_at(underlay, segment)?;
        let local = self
            .document
            .current()
            .underlay(underlay)?
            .to_local([point.x, point.y]);
        Some((underlay, object, local))
    }

    pub(super) fn confirm_trim(&mut self) {
        if self.gesture.trim_cutting {
            self.dispatch_command(AppCommand::Select);
        } else {
            self.gesture.trim_cutting = true;
            self.status_key = "status-underlay-trim";
        }
    }

    pub(super) fn paint_trim(&self, response: &egui::Response, painter: &egui::Painter) {
        let snapshot = self.document.current();
        let draw = |u: &ketchup_model::underlay::Underlay, points: &[[f64; 2]], color| {
            for run in points.windows(2) {
                painter.line_segment(
                    [run[0], run[1]].map(|[x, y]| {
                        self.project(
                            transform_model_point(u.world_transform(), Vec3::new(x, y, 0.)),
                            response.rect,
                        )
                    }),
                    Stroke::new(2.5_f32, color),
                );
            }
        };
        for &(id, object) in &self.gesture.trim_boundaries {
            if let Some(u) = snapshot.underlay(id)
                && let Some(lines) = self.cached_underlay_lines(u)
            {
                let index = ketchup_model::underlay::object_query::ObjectIndex::with_tree(
                    &lines,
                    self.cached_object_tree(u, &lines),
                );
                // A block is picked whole and draws nothing itself.
                for own in index.below(object) {
                    for run in index.own_polylines(own) {
                        draw(u, run, self.palette().accent);
                    }
                }
            }
        }
        if self.gesture.trim_cutting
            && let Some(pointer) = response.hover_pos()
            && let Some((id, object, pick)) = self.underlay_line_at_screen(pointer, response.rect)
            && let Some(u) = snapshot.underlay(id)
            && let Some(lines) = self.cached_underlay_lines(u)
            && let Ok(span) = ketchup_model::underlay::trim::trim_span(
                &snapshot,
                u,
                &lines,
                &ketchup_model::underlay::object_query::ObjectIndex::with_tree(
                    &lines,
                    self.cached_object_tree(u, &lines),
                ),
                object,
                pick,
                &self.gesture.trim_boundaries,
            )
        {
            draw(u, &span.removed, Color32::RED);
        }
    }

    fn trim_click(&mut self, id: UnderlayId, object: u32, pick: [f64; 2]) {
        let boundaries = self.gesture.trim_boundaries.clone();
        let before = self.underlay_object_count(id);
        let trimmed = Some(&[object][..]);
        match self.edit_underlay_objects(
            id,
            trimmed,
            FindRegions::OffUiThread,
            |snapshot, lines| {
                ketchup_model::underlay::trim::plan_trim(
                    snapshot,
                    id,
                    lines,
                    object,
                    pick,
                    &boundaries,
                )
            },
        ) {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    if app.active_tool == ActiveTool::TrimUnderlayLine
                        && app.gesture.trim_cutting
                        && app.gesture.trim_boundaries == boundaries
                    {
                        app.trim_click(id, object, pick);
                    }
                })
            }
            Err(UnderlayEditError::Plan(
                ketchup_model::underlay::edits::UnderlayObjectError::NoCrossing(_),
            )) => self.digest = self.catalog.text("digest-trim-no-crossing"),
            Err(error) => {
                self.digest = self.catalog.format(
                    "digest-underlay-edit-failed",
                    &BTreeMap::from([("reason", error.to_string())]),
                )
            }
            Ok(changes) => {
                self.trimmed_pieces_cut_as(id, object, before);
                self.digest = self.catalog.text("digest-underlay-line-trimmed")
                    + &self.followed_note(&changes)
            }
        }
    }

    /// How many objects the drawing of `id` has as drawn now, those taken out too.
    pub(super) fn underlay_object_count(&self, id: UnderlayId) -> u32 {
        (self.document.current().underlay(id))
            .and_then(|underlay| self.cached_underlay_lines(underlay))
            .map_or(0, |lines| {
                u32::try_from(lines.objects().objects.len()).unwrap_or(u32::MAX)
            })
    }

    /// Whether the drawing of `id` has `object`, not taken out.
    pub(super) fn has_underlay_object(&self, id: UnderlayId, object: u32) -> bool {
        (self.document.current().underlay(id))
            .and_then(|underlay| self.cached_underlay_lines(underlay))
            .zip(usize::try_from(object).ok())
            .is_some_and(|(lines, at)| {
                (lines.objects().objects.get(at)).is_some_and(|object| !object.removed)
            })
    }

    /// The pieces a trim left of `object`, the objects from number `before` on, cut the next
    /// lines where `object` was picked to cut, and only there (R1223og-UL-4). `object` stays
    /// picked: Undo brings it back.
    fn trimmed_pieces_cut_as(&mut self, id: UnderlayId, object: u32, before: u32) {
        let cuts = self.gesture.trim_boundaries.contains(&(id, object));
        for piece in before..self.underlay_object_count(id) {
            if cuts {
                self.gesture.trim_boundaries.insert((id, piece));
            } else {
                self.gesture.trim_boundaries.remove(&(id, piece));
            }
        }
    }

    /// One click of the Trim, Extend or Offset line tool.
    pub(crate) fn click_underlay_line_tool(&mut self, pointer: Pos2, rect: Rect) {
        if self.active_tool == ActiveTool::OffsetUnderlayLine
            && let Some((underlay, object)) = self.gesture.underlay_offset
        {
            self.offset_underlay_line_to(underlay, object, pointer, rect);
            return;
        }
        let Some((underlay, object, pick_mm)) = self.underlay_line_at_screen(pointer, rect) else {
            self.digest = self.catalog.text("digest-underlay-line-required");
            return;
        };
        let (edit, done) = match self.active_tool {
            ActiveTool::TrimUnderlayLine => {
                if self.gesture.trim_cutting {
                    self.trim_click(underlay, object, pick_mm);
                } else if !self.gesture.trim_boundaries.insert((underlay, object)) {
                    self.gesture.trim_boundaries.remove(&(underlay, object));
                }
                return;
            }
            ActiveTool::ExtendUnderlayLine => (
                LineEdit::Extend { pick_mm },
                "digest-underlay-line-extended",
            ),
            _ => {
                // Said now, not after the side was clicked too (R1223og-UL-8).
                if !self.is_underlay_line(underlay, object) {
                    self.digest = self.catalog.text("digest-underlay-offset-not-a-line");
                    return;
                }
                self.gesture.underlay_offset = Some((underlay, object));
                self.status_key = "status-underlay-offset-side";
                return;
            }
        };
        self.apply_underlay_line_edit(underlay, object, edit, done);
    }

    /// Whether object `object` of `underlay` is a straight line.
    fn is_underlay_line(&self, underlay: UnderlayId, object: u32) -> bool {
        let snapshot = self.document.current();
        (snapshot.underlay(underlay)).is_some_and(|found| {
            self.cached_underlay_lines(found)
                .is_some_and(|lines| is_straight_line(&lines, &found.edits, object))
        })
    }

    /// The offset of the picked line to the side of `pointer`: as far as typed, else
    /// through the point clicked.
    fn offset_underlay_line_to(
        &mut self,
        underlay: UnderlayId,
        object: u32,
        pointer: Pos2,
        rect: Rect,
    ) {
        let Some(found) = self.document.current().underlay(underlay).cloned() else {
            self.gesture.underlay_offset = None;
            self.status_key = "status-underlay-offset-line";
            return;
        };
        let height_mm = found.plan_height().unwrap_or(0.0);
        let Some(point) = self.measurement_point_at_screen(pointer, rect, height_mm) else {
            return;
        };
        let typed = self.value_box.input.trim();
        let distance_mm = if typed.is_empty() {
            None
        } else {
            let Some(length) = parse_distance_mm(typed, self.window.decimal) else {
                self.digest = self.catalog.text("digest-sketch-invalid-length");
                return;
            };
            Some(length / found.scale())
        };
        let edit = LineEdit::Offset {
            distance_mm,
            side_mm: found.to_local([point.x, point.y]),
        };
        if self.apply_underlay_line_edit(underlay, object, edit, "digest-underlay-line-offset") {
            self.gesture.underlay_offset = None;
            self.status_key = "status-underlay-offset-line";
            self.value_box.input.clear();
        }
    }

    /// One click of Mirror while objects of a drawing are picked: the first fixes a point
    /// of the mirror line, the second its other point and flips the objects across it, or
    /// with `copy` adds flipped copies and keeps them.
    pub(crate) fn click_underlay_mirror(&mut self, pointer: Pos2, rect: Rect, copy: bool) {
        let Some((underlay, ids)) = self.picked_underlay_objects() else {
            return;
        };
        let Some(found) = self.document.current().underlay(underlay).cloned() else {
            return;
        };
        let height_mm = found.plan_height().unwrap_or(0.0);
        let Some(point) = self.measurement_point_at_screen(pointer, rect, height_mm) else {
            return;
        };
        let Some(from) = self.gesture.underlay_mirror_from.take() else {
            self.gesture.underlay_mirror_from = Some([point.x, point.y]);
            self.status_key = "status-underlay-mirror-second";
            return;
        };
        self.status_key = "status-underlay-mirror-first";
        let Some(map) = mirror_across(found.to_local(from), found.to_local([point.x, point.y]))
        else {
            self.digest = self.catalog.text("digest-underlay-mirror-line-required");
            return;
        };
        self.mirror_underlay_objects_in_window(underlay, ids, map, copy);
    }

    fn mirror_underlay_objects_in_window(
        &mut self,
        underlay: UnderlayId,
        ids: Vec<u32>,
        map: Affine,
        copy: bool,
    ) {
        match self.transform_underlay_objects(underlay, &ids, &map, copy, FindRegions::OffUiThread)
        {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.mirror_underlay_objects_in_window(underlay, ids, map, copy);
                });
            }
            Ok(changes) => {
                self.digest = self.catalog.text("digest-underlay-objects-mirrored")
                    + &self.followed_note(&changes);
            }
            Err(error) => {
                self.digest = self.catalog.format(
                    "digest-underlay-edit-failed",
                    &BTreeMap::from([("reason", error.to_string())]),
                );
            }
        }
    }

    pub(super) fn apply_underlay_line_edit(
        &mut self,
        underlay: UnderlayId,
        object: u32,
        edit: LineEdit,
        done: &'static str,
    ) -> bool {
        match self.edit_underlay_line(underlay, object, edit, FindRegions::OffUiThread) {
            Err(UnderlayEditError::FindingRegions(batch)) => {
                self.await_followed_regions(batch, move |app| {
                    app.apply_underlay_line_edit(underlay, object, edit, done);
                });
                true
            }
            Ok(changes) => {
                self.digest = self.catalog.text(done) + &self.followed_note(&changes);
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
}

/// The flip of the plane across the line through `a` and `b`; none when they coincide.
fn mirror_across(a: [f64; 2], b: [f64; 2]) -> Option<Affine> {
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    if !length.is_finite() || length <= limits::MIN_LENGTH_MM {
        return None;
    }
    let [x, y] = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
    let [m00, m01, m11] = [x * x - y * y, 2.0 * x * y, y * y - x * x];
    Some([
        [m00, m01, a[0] - m00 * a[0] - m01 * a[1]],
        [m01, m11, a[1] - m01 * a[0] - m11 * a[1]],
    ])
}
